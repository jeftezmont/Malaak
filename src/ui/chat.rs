use super::Mode;
use crate::{
    inbox::{Inbox, Message},
    photos::Photo,
};
use opentui::prelude::*;
use std::collections::BTreeMap;

/// Reuse the native image between frames, including while typing and scrolling.
struct Picture {
    view: ImageView,
    source: Option<Photo>,
}

impl Picture {
    fn new(app: &App) -> Self {
        Self {
            view: ImageView::new(app)
                .shrink(0.0)
                .align_self(Align::Start)
                .visible(false),
            source: None,
        }
    }

    fn show(&mut self, source: Option<&Photo>, width: u16, height: u16) -> bool {
        if self.source.as_ref() != source {
            self.source = source.cloned();
            self.view.image(None);
            if let Some(bytes) = source.and_then(Photo::bytes) {
                let _ = self.view.load(&bytes);
            }
        }
        let (w, h) = self
            .view
            .fitted_size(width.into(), height.into(), self.view.cell_aspect());
        self.view.visible(w > 0).size(w as u16, h as u16);
        w > 0
    }
}

struct MessageRow {
    root: View,
    text: Text,
    picture: Option<Picture>,
}

impl MessageRow {
    fn new(app: &App, outgoing: bool) -> Self {
        let theme = app.theme();
        let text = Text::new(app, "").wrap(WrapMode::Word);
        let root = View::new(app).shrink(0.0).padding_x(1).child(&text);
        if outgoing {
            root.bg(theme.surface)
                .border(BorderStyle::Heavy)
                .border_sides(Sides::LEFT)
                .border_color(theme.accent);
        }
        Self {
            root,
            text,
            picture: None,
        }
    }

    fn update(&mut self, app: &App, inbox: &Inbox, message: &Message, width: u16, height: u16) {
        let theme = app.theme();
        if self.picture.is_none() && message.photo.is_some() {
            let picture = Picture::new(app);
            self.root.add(&picture.view);
            self.picture = Some(picture);
        }
        let shown = self.picture.as_mut().is_some_and(|picture| {
            picture.show(
                message.photo.as_ref(),
                width.min(54),
                (height / 3).clamp(3, 12),
            )
        });
        let text = if shown {
            message.text.trim_start_matches("[Foto]").trim_start()
        } else {
            &message.text
        };
        let replying = inbox.replying && Some(message.id) == inbox.target;
        let color = if replying || message.outgoing {
            theme.accent
        } else {
            theme.foreground
        };
        self.text.set_text(vec![
            inbox.author(message).fg(color).bold(),
            format!("  {}{}", message.time(), message.delivery).fg(theme.muted),
            if replying { "  ·  Respondiendo" } else { "" }.fg(theme.accent),
            if text.is_empty() { "" } else { "\n" }.into_span(),
            text.into_span(),
        ]);
    }
}

pub(super) struct ChatPane {
    pub root: View,
    pub scroll: ScrollBox,
    pub editor: Textarea,
    pub path: Input,
    title: Text,
    preview: Text,
    rows: BTreeMap<i64, MessageRow>,
    prepend_height: Option<f32>,
    composer: View,
    attachment: View,
    thumbnail: Picture,
    filename: Text,
    prompt: Text,
    action: Text,
}

impl ChatPane {
    pub fn new(app: &App) -> Self {
        let theme = app.theme();
        let root = View::new(app).grow(1.0).min_width(0).padding_x(2);
        let title = Text::new(app, "").height(1).truncate(true).bold();
        let preview = Text::new(app, "").wrap(WrapMode::Word).shrink(0.0);
        let scroll = ScrollBox::new(app)
            .grow(1.0)
            .min_height(0)
            .sticky(true)
            .scrollbar_arrows(false)
            .gap(1)
            .child(&preview);

        // Keep the editor out of the scroll box. Its upper edge grows with the draft.
        let editor = Textarea::new(app)
            .min_height(1)
            .wrap(WrapMode::Word)
            .colors(theme.foreground, theme.surface)
            .focused_colors(theme.foreground, theme.input_focused_bg)
            .cursor_color(theme.accent)
            .bind("shift+enter", EditorAction::Newline)
            .bind("alt+enter", EditorAction::Newline)
            .bind("ctrl+enter", EditorAction::Newline)
            .bind("ctrl+j", EditorAction::Newline);
        let path = Input::new(app)
            .height(1)
            .bind("ctrl+v", EditorAction::Paste)
            .placeholder("Ruta de la foto · JPEG, PNG o WebP");
        let thumbnail = Picture::new(app);
        let filename = Text::new(app, "").grow(1.0).min_width(0).truncate(true);
        let attachment = View::new(app)
            .row()
            .align_items(Align::Center)
            .gap(2)
            .child(&thumbnail.view)
            .child(&filename);
        let prompt = Text::new(app, "").grow(1.0).min_width(0).truncate(true);
        let action = Text::new(app, "").fg(theme.muted).shrink(0.0);
        let meta = View::new(app)
            .row()
            .height(1)
            .gap(1)
            .child(&prompt)
            .child(&action);
        let composer = View::new(app)
            .shrink(0.0)
            .padding_x(1)
            .border(BorderStyle::Heavy)
            .border_sides(Sides::LEFT)
            .child(&path)
            .child(&attachment)
            .child(&editor)
            .child(&meta);
        root.add(&title).add(&scroll).add(&composer);
        Self {
            root,
            scroll,
            editor,
            path,
            title,
            preview,
            rows: BTreeMap::new(),
            prepend_height: None,
            composer,
            attachment,
            thumbnail,
            filename,
            prompt,
            action,
        }
    }

    pub fn switch_chat(&mut self, inbox: &Inbox) {
        for row in self.rows.values() {
            row.root.detach();
        }
        self.rows.clear();
        self.prepend_height = None;
        // Reset the undo stack even when two chats happen to have identical drafts.
        self.editor.set_text(inbox.draft_text());
        self.scroll.scroll_to_bottom();
    }

    pub fn resized_history(&mut self, height: f32) {
        // Wait for layout to measure the actual height of wrapped messages.
        if let Some(previous) = self.prepend_height.take()
            && height > previous
        {
            let y = self.scroll.scroll_position().1 + f64::from(height - previous);
            self.scroll.scroll_to(0.0, y);
        }
    }

    pub fn reveal(&self, id: i64) -> bool {
        let Some(row) = self.rows.get(&id) else {
            return false;
        };
        if !row.root.is_shown() || row.root.rect().height == 0.0 {
            return false;
        }
        self.scroll.scroll_into_view(&row.root);
        true
    }

    pub fn draw(&mut self, app: &App, inbox: &Inbox, choice: Option<i64>, mode: Mode) {
        let theme = app.theme();
        let (width, height) = app.size();
        let roomy = height >= 16;
        let active = inbox.active.is_some();
        let editing = matches!(mode, Mode::Compose | Mode::Attach);
        let inner_width = width
            .saturating_sub(if width >= 96 { 34 } else { 0 })
            .saturating_sub(if width < 60 { 6 } else { 8 })
            .max(1);
        let chat = inbox.active.or(choice).and_then(|id| inbox.chats.get(&id));
        let name = chat.map_or("Conversación", |c| c.title.as_str());
        self.root
            .padding_y(u16::from(roomy))
            .padding_x(if width < 60 { 1 } else { 2 });
        self.title.set_text(vec![
            name.into_span(),
            if inbox.loading && !inbox.messages.is_empty() {
                "  ·  Cargando historial…"
            } else {
                ""
            }
            .fg(theme.muted),
        ]);
        self.scroll
            .focusable(mode == Mode::History)
            .margin_edge(Edge::Top, u16::from(roomy))
            .margin_edge(Edge::Bottom, u16::from(height >= 12))
            .justify(if active { Justify::End } else { Justify::Start });

        self.preview
            .visible(chat.is_some() && (inbox.messages.is_empty() || (active && inbox.at_start)));
        if !active {
            if let Some(last) = chat.and_then(|c| c.last.as_ref()) {
                self.preview.set_text(vec![
                    inbox.author(last).fg(theme.accent).bold(),
                    format!("  {}\n", last.time()).fg(theme.muted),
                    last.text.as_str().into_span(),
                ]);
            } else {
                self.preview
                    .set_text("Aún no hay mensajes.".fg(theme.muted));
            }
        } else {
            if inbox.messages.is_empty() {
                let message = if inbox.loading {
                    "Cargando conversación…"
                } else {
                    "Aún no hay mensajes."
                };
                self.preview.set_text(message.fg(theme.muted));
            } else if inbox.at_start {
                self.preview
                    .set_text("Inicio de la conversación".fg(theme.muted));
            }
            self.draw_messages(app, inbox, inner_width, height);
        }

        let photo = inbox.attachment();
        self.path
            .visible(mode == Mode::Attach)
            .focusable(mode == Mode::Attach);
        self.attachment.visible(photo.is_some());
        self.thumbnail.show(
            photo.map(|p| &p.preview),
            (inner_width / 3).clamp(3, 24),
            (height / 5).clamp(1, 5),
        );
        if let Some(photo) = photo {
            self.filename.set_text(vec![
                photo.name.as_str().bold(),
                format!("  ·  {} × {}", photo.width, photo.height).fg(theme.muted),
            ]);
        }
        self.composer
            .bg(if editing {
                theme.input_focused_bg
            } else {
                theme.surface
            })
            .border_color(if editing { theme.accent } else { theme.border })
            .padding_edge(Edge::Top, u16::from(roomy))
            .gap(u16::from(roomy));
        self.editor
            .focusable(active)
            .max_height((height / 4).clamp(1, 6))
            .placeholder(if photo.is_some() {
                "Añade un comentario…"
            } else if active {
                "Escribe un mensaje…"
            } else if chat.is_some() {
                "Pulsa Enter para abrir el chat"
            } else {
                "Elige un chat para escribir"
            });
        if self.editor.text() != inbox.draft_text() {
            self.editor.set_text(inbox.draft_text());
        }
        let (label, context) = if mode == Mode::Attach {
            ("Adjuntar foto", name)
        } else if !active && chat.is_some() {
            ("Vista previa", "")
        } else if inbox.replying
            && let Some(message) = inbox.target.and_then(|id| inbox.messages.get(&id))
        {
            ("Responder a", inbox.author(message))
        } else if !active {
            ("Mensaje", "")
        } else {
            ("Mensaje", name)
        };
        self.prompt.set_text(vec![
            label
                .fg(if editing { theme.accent } else { theme.muted })
                .bold(),
            format!("  {context}").fg(theme.muted),
        ]);
        self.action.set_text(match mode {
            Mode::Compose => "Enter enviar",
            Mode::History => "Enter escribir",
            Mode::List if active => "Esc retomar",
            _ => "",
        });
    }

    fn draw_messages(&mut self, app: &App, inbox: &Inbox, width: u16, height: u16) {
        if let (Some(first), Some(new_first)) =
            (self.rows.keys().next(), inbox.messages.keys().next())
            && new_first < first
        {
            let old_height = self.scroll.content_view().rect().height;
            let end = f64::from(old_height - self.scroll.rect().height);
            if self.scroll.scroll_position().1 < end {
                self.prepend_height = Some(old_height);
            }
        }
        self.rows.retain(|id, row| {
            if inbox.messages.contains_key(id) {
                return true;
            }
            row.root.detach();
            false
        });
        for (index, message) in inbox.messages.values().enumerate() {
            let row = self.rows.entry(message.id).or_insert_with(|| {
                let row = MessageRow::new(app, message.outgoing);
                // The first child is the preview, including while hidden.
                self.scroll.insert(index + 1, &row.root);
                row
            });
            row.update(app, inbox, message, width, height);
        }
    }
}
