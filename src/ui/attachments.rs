use super::{Mode, Screen};
use crate::photos::{Attachment, Source, image_path};
use opentui::{native::ClipboardOutcome, prelude::*};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

pub(super) enum Paste {
    Photo(Attachment),
    Text(String),
}

type Prepared = std::result::Result<Paste, &'static str>;
pub(super) type Import = Receiver<Prepared>;

// Decoding a screenshot and encoding a JPEG must not stall typing or TDLib.
fn prepare(tx: Sender<Prepared>, source: Source) {
    std::thread::spawn(move || {
        let _ = tx.send(Attachment::prepare(source).map(Paste::Photo));
    });
}

fn clipboard(tx: Sender<Prepared>, outcome: ClipboardOutcome) {
    let result = match outcome {
        ClipboardOutcome::Read { mime_type, data } if mime_type.starts_with("image/") => {
            return prepare(tx, Source::Clipboard(data));
        }
        ClipboardOutcome::Read { data, .. } => match String::from_utf8(data) {
            Ok(text) => {
                if let Some(path) = image_path(&text) {
                    return prepare(tx, Source::File(path));
                }
                Ok(Paste::Text(text))
            }
            Err(_) => Err("No se pudo leer el portapapeles."),
        },
        ClipboardOutcome::LimitExceeded => {
            Err("Imagen demasiado grande. Usa Ctrl+O para adjuntarla.")
        }
        _ => Err("Sin imagen en el portapapeles. Usa Ctrl+O para adjuntar."),
    };
    let _ = tx.send(result);
}

impl Screen {
    pub(super) fn importing(&self) -> bool {
        self.import.is_some()
    }

    pub(super) fn begin_import(&mut self) -> Option<Sender<Prepared>> {
        if self.importing() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        self.import = Some(rx);
        self.inbox.status = "Preparando imagen…".into();
        Some(tx)
    }

    pub(super) fn paste_clipboard(&mut self, app: &App) {
        if let Some(tx) = self.begin_import() {
            app.read_clipboard_as(
                &[
                    "image/png",
                    "image/jpeg",
                    "image/webp",
                    "text/uri-list",
                    "text/plain",
                ],
                move |_, outcome| clipboard(tx, outcome),
            );
        }
    }

    pub(super) fn import_path(&mut self, text: &str) -> bool {
        let Some(path) = image_path(text) else {
            return false;
        };
        if self.inbox.attachment().is_some() {
            self.inbox.status = "Una foto por mensaje. Ctrl+X quita la actual.".into();
        } else if let Some(tx) = self.begin_import() {
            prepare(tx, Source::File(path));
        }
        true
    }

    pub(super) fn poll_import(&mut self, app: &App) -> bool {
        let Some(rx) = &self.import else { return false };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("No se pudo preparar la imagen."),
            Ok(result) => result,
        };
        self.import = None;
        match result {
            Ok(Paste::Photo(_)) if self.inbox.attachment().is_some() => {
                self.inbox.status = "Una foto por mensaje. Ctrl+X quita la actual.".into();
            }
            Ok(Paste::Photo(photo)) => self.inbox.attach(Some(photo)),
            Ok(Paste::Text(text)) => {
                self.inbox.status.clear();
                // Deliver a regular paste after the screen borrow is released.
                if self.mode == Mode::Compose {
                    let editor = self.w.chat.editor.clone();
                    app.defer(move |cx| {
                        if editor.is_focused() {
                            cx.app().dispatch(Event::Paste(text));
                        }
                    });
                }
            }
            Err(message) => self.inbox.status = message.into(),
        }
        true
    }
}
