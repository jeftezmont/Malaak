use directories::BaseDirs;
use image::{DynamicImage, ImageDecoder, ImageReader, codecs::jpeg::JpegEncoder};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempPath;

const PREVIEW_LIMIT: u64 = 2 * 1024 * 1024;
const SOURCE_LIMIT: u64 = 32 * 1024 * 1024;
const INVALID: &str = "Usa una imagen JPEG, PNG o WebP válida.";

#[derive(Clone, PartialEq)]
pub enum Photo {
    Remote(i64),
    Local(PathBuf),
    Inline(Arc<[u8]>),
}

impl Photo {
    pub fn local(file: &Value) -> Option<Self> {
        let local = &file["local"];
        let path = local["path"].as_str()?;
        (local["is_downloading_completed"] == true && !path.is_empty())
            .then(|| Self::Local(path.into()))
    }

    fn file(file: &Value) -> Option<Self> {
        let bytes = file["size"]
            .as_u64()
            .unwrap_or(0)
            .max(file["expected_size"].as_u64().unwrap_or(0));
        if bytes > PREVIEW_LIMIT {
            return None;
        }
        if let Some(local) = Self::local(file) {
            return Some(local);
        }
        let id = file["id"].as_i64()?;
        (id > 0 && file["local"]["can_be_downloaded"] == true).then_some(Self::Remote(id))
    }

    pub fn parse(content: &Value) -> Option<Self> {
        if content["is_secret"] == true || content["has_spoiler"] == true {
            return None;
        }
        match content["@type"].as_str()? {
            "messagePhoto" => content["photo"]["sizes"]
                .as_array()?
                .iter()
                .filter_map(|size| {
                    let side = size["width"].as_u64()?.max(size["height"].as_u64()?);
                    // Prefer a Telegram preview near 400 px rather than fetching the original.
                    if side == 0 || side > 1280 {
                        return None;
                    }
                    let photo = Self::file(&size["photo"])?;
                    Some((side.abs_diff(400), photo))
                })
                .min_by_key(|(distance, _)| *distance)
                .map(|(_, photo)| photo),
            "messageDocument"
                if content["document"]["mime_type"]
                    .as_str()?
                    .starts_with("image/") =>
            {
                Self::file(&content["document"]["thumbnail"]["file"])
            }
            _ => None,
        }
    }

    pub fn download(id: i64, extra: Value) -> Value {
        // TDLib runs this asynchronously; its final response includes the local path.
        json!({"@type":"downloadFile","file_id":id,"priority":8,"offset":0,
            "limit":PREVIEW_LIMIT,"synchronous":true,"@extra":extra})
    }

    pub fn bytes(&self) -> Option<Arc<[u8]>> {
        match self {
            Self::Remote(_) => None,
            Self::Inline(bytes) => Some(bytes.clone()),
            Self::Local(path) => {
                let bytes = read_image(path, PREVIEW_LIMIT).ok()?;
                let (w, h) = ImageReader::new(Cursor::new(&bytes))
                    .with_guessed_format()
                    .ok()?
                    .into_dimensions()
                    .ok()?;
                (w.max(h) <= 1280).then(|| bytes.into())
            }
        }
    }
}

fn read_image(path: &Path, limit: u64) -> Result<Vec<u8>, &'static str> {
    const UNREADABLE: &str = "No se pudo leer la imagen. Revisa la ruta.";
    if !path.is_file() {
        return Err(UNREADABLE);
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| UNREADABLE)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if bytes.len() as u64 > limit {
        return Err("La imagen es demasiado grande.");
    }
    Ok(bytes)
}

/// A dropped file usually arrives as a quoted or shell-escaped path. Treat it
/// strictly as a path, never as a command, and leave normal pasted prose alone.
pub fn image_path(text: &str) -> Option<PathBuf> {
    let raw = text.trim();
    if raw.is_empty() || raw.contains(['\n', '\r', '\0']) {
        return None;
    }
    let raw = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(raw);
    let path = if let Some(uri) = raw.strip_prefix("file://") {
        let local = uri.strip_prefix("localhost").unwrap_or(uri);
        if !local.starts_with('/') {
            return None;
        }
        PathBuf::from(percent_decode_str(local).decode_utf8().ok()?.as_ref())
    } else {
        let mut chars = raw.chars();
        let mut plain = String::new();
        while let Some(ch) = chars.next() {
            plain.push(if ch == '\\' { chars.next()? } else { ch });
        }
        if let Some(home) = plain.strip_prefix("~/") {
            BaseDirs::new()?.home_dir().join(home)
        } else {
            PathBuf::from(plain)
        }
    };
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        return None;
    }
    (path.is_absolute() || path.is_file()).then_some(path)
}

pub enum Source {
    File(PathBuf),
    Clipboard(Vec<u8>),
}

pub struct Attachment {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub preview: Photo,
    // The upload owns its private copy until delivery, including during retries.
    file: TempPath,
}

impl Attachment {
    pub fn prepare(source: Source) -> Result<Self, &'static str> {
        let (name, bytes) = match source {
            Source::File(path) => {
                let name = path
                    .file_name()
                    .ok_or(INVALID)?
                    .to_string_lossy()
                    .chars()
                    .filter(|c| !c.is_control())
                    .collect();
                (name, read_image(&path, SOURCE_LIMIT)?)
            }
            Source::Clipboard(bytes) => ("Portapapeles".to_owned(), bytes),
        };
        let mut decoder = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|_| INVALID)?
            .into_decoder()
            .map_err(|_| INVALID)?;
        let (w, h) = decoder.dimensions();
        if w.min(h) == 0 || u64::from(w) * u64::from(h) > 36_000_000 {
            return Err("La imagen supera los 36 megapíxeles.");
        }
        if w.max(h) > 20 * w.min(h) {
            return Err("Telegram no admite fotos con proporción mayor a 20:1.");
        }
        let orientation = decoder.orientation().map_err(|_| INVALID)?;
        let mut image = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
        image.apply_orientation(orientation);
        if w.max(h) > 2560 {
            image = image.thumbnail(2560, 2560);
        }
        let (width, height) = (image.width(), image.height());
        let rgb = if image.has_alpha() {
            let rgba = image.into_rgba8();
            image::RgbImage::from_fn(width, height, |x, y| {
                let [r, g, b, alpha] = rgba.get_pixel(x, y).0;
                image::Rgb(
                    [r, g, b].map(|c| 255 - (u16::from(255 - c) * u16::from(alpha) / 255) as u8),
                )
            })
        } else {
            image.into_rgb8()
        };
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode_image(&rgb)
            .map_err(|_| INVALID)?;
        if jpeg.len() > 10 * 1024 * 1024 {
            return Err("La foto supera el límite de 10 MB de Telegram.");
        }
        let mut file = tempfile::Builder::new()
            .prefix("malaak-")
            .suffix(".jpg")
            .tempfile()
            .map_err(|_| "No se pudo crear la foto temporal.")?;
        file.write_all(&jpeg)
            .map_err(|_| "No se pudo guardar la foto temporal.")?;
        if width.max(height) > 480 {
            jpeg.clear();
            let small = DynamicImage::ImageRgb8(rgb).thumbnail(480, 480);
            JpegEncoder::new_with_quality(&mut jpeg, 85)
                .encode_image(&small)
                .map_err(|_| INVALID)?;
        }
        Ok(Self {
            name,
            width,
            height,
            preview: Photo::Inline(jpeg.into()),
            file: file.into_temp_path(),
        })
    }

    pub fn content(&self, caption: Value) -> Value {
        json!({"@type":"inputMessagePhoto",
            "photo":{"@type":"inputFileLocal","path":self.file.to_string_lossy()},
            "width":self.width,"height":self.height,"caption":caption,
            "added_sticker_file_ids":[],"show_caption_above_media":false,"has_spoiler":false})
    }
}
