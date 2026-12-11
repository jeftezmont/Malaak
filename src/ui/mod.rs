mod attachments;
mod chat;
mod login;
#[cfg(test)]
mod tests;

use crate::{Backend, auth::Phase, inbox::Inbox};
use chat::ChatPane;
use opentui::{input::KeyEventKind, prelude::*, widget::ScrollCause};
use serde_json::Value;
use std::{cell::RefCell, rc::Rc, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    List,
    History,
    Compose,
    Attach,
    Search,
}

struct Widgets {
    auth: View,
    work: View,
    brand: Text,
    side: View,
    list_title: Text,
    search: Input,
    list: Select,
    empty: Text,
    chat: ChatPane,
    status: Text,
    keys: Text,
}
impl Widgets {
    fn new(app: &App) -> Self {
        let t = app.theme();
        let auth = View::new(app).grow(1.0);
        let work = View::new(app).grow(1.0);
        let brand = Text::new(app, "").height(1).shrink(0.0);
        let status = Text::new(app, "")
            .grow(1.0)
            .min_width(0)
            .height(1)
            .align(Alignment::Right)
            .fg(t.highlight_fg)
            .truncate(true);
        let top = View::new(app)
            .row()
            .height(1)
            .bg(t.highlight_bg)
            .padding_x(1)
            .gap(1)
            .child(&brand)
            .child(&status);
        let body = View::new(app).row().grow(1.0).min_height(0);
        let side = View::new(app).bg(t.surface).padding_x(1).padding_y(1);
        let list_title = Text::new(app, "").bold().height(1).truncate(true);
        let search = Input::new(app)
            .placeholder("Nombre de chat o último mensaje…")
            .height(1);
        let list = Select::new(app)
            .grow(1.0)
            .item_spacing(1)
            .show_scroll_indicator(true);
        let empty = Text::new(app, "").fg(t.muted);
        side.add(&list_title).add(&search).add(&list).add(&empty);
        let chat = ChatPane::new(app);
        body.add(&side).add(&chat.root);
        let keys = Text::new(app, "").fg(t.muted).height(1).truncate(true);
        let footer = View::new(app).padding_x(1).bg(t.surface).child(&keys);
        work.add(&top).add(&body).add(&footer);
        app.root().bg(t.background).add(&auth).add(&work);
        Self {
            auth,
            work,
            brand,
            side,
            list_title,
            search,
            list,
            empty,
            chat,
            status,
            keys,
        }
    }
}

struct Screen {
    backend: Backend,
    inbox: Inbox,
    w: Widgets,
    mode: Mode,
    all: bool,
    rows: Vec<i64>,
    query: String,
    reveal_target: bool,
    import: Option<attachments::Import>,
}

impl Screen {
    fn pump(&mut self) -> bool {
        let mut changed = false;
        for _ in 0..160 {
            let Some(event) = self.backend.receive() else {
                break;
            };
            let previous = self.inbox.active;
            if let Some(requests) = self.inbox.apply(&event) {
                changed = true;
                self.send(requests);
                if self.inbox.active != previous {
                    self.enter_chat(false);
                }
            }
        }
        if changed && self.inbox.active.is_some() {
            let requests = self.inbox.photo_requests();
            self.send(requests);
        }
        changed
    }
    fn send(&mut self, requests: impl IntoIterator<Item = Value>) {
        for r in requests {
            self.backend.send(r);
        }
    }
    fn choice(&self) -> Option<i64> {
        self.rows.get(self.w.list.selected()).copied()
    }
    fn open(&mut self, chat: i64, find_mention: bool) {
        if self.inbox.active != Some(chat) {
            let requests = self.inbox.open(chat, find_mention);
            self.send(requests);
            self.enter_chat(find_mention);
        } else {
            self.focus(Mode::Compose);
        }
    }
    fn enter_chat(&mut self, find_mention: bool) {
        // Dropping the receiver prevents a late clipboard read reaching the next chat.
        self.import = None;
        self.reveal_target = self.inbox.show_context(find_mention);
        self.w.chat.switch_chat(&self.inbox);
        self.focus(Mode::Compose);
    }
    fn next(&mut self) {
        let rows = self.inbox.rows(false, "");
        if rows.is_empty() {
            self.inbox.status = "No quedan pendientes.".into();
        } else {
            let current = if self.mode == Mode::List {
                self.choice()
            } else {
                self.inbox.active
            };
            let index = rows
                .iter()
                .position(|id| Some(*id) == current)
                .map_or(0, |i| (i + 1) % rows.len());
            self.open(rows[index], true);
        }
    }
    fn reply(&mut self, enabled: bool) {
        self.inbox.set_replying(enabled);
        self.reveal_target = self.inbox.replying;
        self.focus(Mode::Compose);
    }
    fn focus(&mut self, mode: Mode) {
        // Moving focus does not close the conversation or reset its scroll position.
        if self.mode == Mode::Search && mode != Mode::Search {
            self.query.clear();
            self.w.search.set_value("");
        }
        if self.mode == Mode::Attach && mode != Mode::Attach {
            self.w.chat.path.set_value("");
        }
        self.mode = mode;
    }
    fn submit(&mut self) {
        if self.importing() {
            self.inbox.status = "Espera a que se prepare la imagen.".into();
            return;
        }
        // Some terminals type dropped paths instead of sending a paste event.
        if self.inbox.attachment().is_none() && self.import_path(&self.w.chat.editor.text()) {
            self.inbox.edit_draft("");
            return;
        }
        if let Some(request) = self.inbox.send_message() {
            self.reveal_target = false;
            self.backend.send(request);
            self.w.chat.scroll.scroll_to_bottom();
        }
    }
    fn load_older(&mut self) {
        if let Some(request) = self.inbox.older() {
            self.backend.send(request);
        }
    }

    fn scroll_up(&mut self, action: ScrollAction) {
        self.reveal_target = false;
        self.w.chat.scroll.perform(action);
        if self.w.chat.scroll.scroll_position().1 <= 5.0 {
            self.load_older();
        }
    }
    fn handle_auth_key(&mut self, app: &App, key: &KeyEvent) {
        if key.matches("escape") || key.matches("ctrl+c") {
            app.quit();
            return;
        }
        if let Phase::Password { checking } = self.inbox.auth.phase {
            if checking {
                return;
            }
            if key.matches("enter") {
                if let Some(r) = self.inbox.auth.submit_password() {
                    self.backend.send(r);
                }
            } else if key.matches("backspace") {
                self.inbox.auth.secret.pop();
            } else if key.matches("ctrl+u") {
                self.inbox.auth.secret = Default::default();
            } else if let KeyCode::Char(ch) = key.code
                && !ch.is_control()
                && !key.modifiers.contains(Modifiers::CTRL)
                && !key.modifiers.contains(Modifiers::ALT)
                && !key.modifiers.contains(Modifiers::SUPER)
            {
                self.inbox.auth.secret.push(ch);
            }
        } else if key.matches("q") {
            app.quit();
        } else if key.matches("r")
            && let Some(r) = self.inbox.auth.retry()
        {
            self.backend.send(r);
        }
    }
    /// True when the key belongs to the screen rather than the focused widget.
    fn key(&mut self, app: &App, key: &KeyEvent) -> bool {
        if !matches!(self.inbox.auth.phase, Phase::Ready) {
            self.handle_auth_key(app, key);
            return true;
        }
        // A late resume response must never interrupt manual navigation.
        self.inbox.resume = false;
        if key.matches("ctrl+c") {
            app.quit();
            return true;
        }
        if self.mode != Mode::Search && key.matches("ctrl+k") {
            self.all = true;
            self.focus(Mode::Search);
            return true;
        }
        if self.mode != Mode::Search && key.matches("tab") {
            self.all = !self.all;
            self.focus(Mode::List);
            return true;
        }
        match self.mode {
            Mode::Compose => {
                if key.matches("escape") {
                    self.focus(Mode::History);
                } else if key.matches("enter") {
                    self.submit();
                } else if key.matches("ctrl+v") || key.matches("super+v") {
                    self.paste_clipboard(app);
                } else if key.matches("ctrl+o") {
                    if self.inbox.attachment().is_some() {
                        self.inbox.status = "Pulsa Ctrl+X para quitar la foto actual.".into();
                    } else if !self.importing() {
                        self.focus(Mode::Attach);
                    }
                } else if key.matches("ctrl+x")
                    && (self.importing() || self.inbox.attachment().is_some())
                {
                    self.import = None;
                    self.inbox.attach(None);
                } else if key.matches("ctrl+r") {
                    self.reply(!self.inbox.replying);
                } else if key.matches("pageup") {
                    self.scroll_up(ScrollAction::PageUp);
                } else if key.matches("pagedown") {
                    self.reveal_target = false;
                    self.w.chat.scroll.perform(ScrollAction::PageDown);
                } else {
                    return false;
                }
            }
            Mode::Attach => {
                if key.matches("escape") {
                    self.inbox.status.clear();
                    self.focus(Mode::Compose);
                } else if key.matches("enter") {
                    if self.import_path(&self.w.chat.path.value()) {
                        self.focus(Mode::Compose);
                    } else {
                        self.inbox.status = "Indica la ruta de una imagen JPEG, PNG o WebP.".into();
                    }
                } else {
                    return false;
                }
            }
            Mode::Search => {
                if key.matches("escape") {
                    self.focus(Mode::List);
                } else if key.matches("enter") {
                    if let Some(chat) = self.choice() {
                        self.open(chat, false);
                    }
                } else if key.matches("down") || key.matches("up") {
                    let index = self.w.list.selected();
                    let new_index = if key.matches("down") {
                        index.saturating_add(1)
                    } else {
                        index.saturating_sub(1)
                    };
                    self.w.list.select(new_index);
                } else {
                    return false;
                }
            }
            _ if key.matches("q") => app.quit(),
            _ if key.matches("/") => {
                self.all = true;
                self.focus(Mode::Search);
            }
            _ if key.matches("n") => self.next(),
            Mode::List if key.matches("escape") && self.inbox.active.is_some() => {
                self.focus(Mode::Compose);
            }
            Mode::List if key.matches("l") => {
                if let Some(r) = self.inbox.load_more_chats() {
                    self.backend.send(r);
                }
            }
            Mode::List if key.matches("enter") || key.matches("r") => {
                if let Some(chat) = self.choice() {
                    self.open(chat, !self.all || key.matches("r"));
                    if key.matches("r") {
                        self.reply(true);
                    }
                }
            }
            Mode::History if key.matches("escape") => self.focus(Mode::List),
            Mode::History if key.matches("enter") => self.focus(Mode::Compose),
            Mode::History if key.matches("r") => self.reply(true),
            Mode::History if key.matches("up") || key.matches("k") => {
                self.scroll_up(ScrollAction::Up);
            }
            Mode::History if key.matches("pageup") => self.scroll_up(ScrollAction::PageUp),
            Mode::History if key.matches("home") => self.scroll_up(ScrollAction::Top),
            Mode::History if key.matches("u") => self.load_older(),
            _ => return false,
        }
        true
    }

    fn draw(&mut self, app: &App) {
        let ready = matches!(self.inbox.auth.phase, Phase::Ready);
        self.w.auth.visible(!ready);
        self.w.work.visible(ready);
        if !ready {
            app.blur();
            login::draw(app, &self.w.auth, &self.inbox.auth);
            return;
        }
        self.w.auth.clear();
        let (width, _) = app.size();
        let wide = width >= 96;
        let browsing = matches!(self.mode, Mode::List | Mode::Search);
        let previous = self.choice();
        self.rows = self.inbox.rows(self.all, &self.query);
        let options = self.rows.iter().map(|id| {
            let c = &self.inbox.chats[id];
            let name = format!("{}  {}", c.marker(), c.title);
            let preview = c
                .last
                .as_ref()
                .map(|m| m.text.replace('\n', " "))
                .unwrap_or_default();
            (name, preview)
        });
        let highlight = if browsing {
            previous
        } else {
            self.inbox.active
        };
        let active_visible = browsing || self.rows.iter().any(|id| Some(*id) == highlight);
        self.w
            .list
            .options(options)
            .focusable(self.mode == Mode::List)
            .show_indicator(active_visible)
            .selected_colors(
                app.theme().foreground,
                if active_visible {
                    app.theme().highlight_bg
                } else {
                    app.theme().surface
                },
            );
        if let Some(index) = self.rows.iter().position(|id| Some(*id) == highlight) {
            self.w.list.select(index);
        }
        let scope = if self.all {
            "Todos los chats"
        } else {
            "Pendientes"
        };
        self.w.brand.set_text(vec![
            "Malaak".fg(app.theme().highlight_fg).bold(),
            match self.backend {
                Backend::Demo(_) => "   /   Demo local".fg(app.theme().highlight_fg),
                Backend::Live(_) => "   /   Telegram".fg(app.theme().highlight_fg),
            },
        ]);
        self.w
            .side
            .visible(wide || browsing)
            .width(if wide { 34 } else { width })
            .shrink(0.0);
        self.w.chat.root.visible(wide || !browsing);
        self.w
            .list_title
            .set_text(format!("{scope}  ·  {}", self.rows.len()));
        self.w.list.visible(!self.rows.is_empty());
        self.w
            .empty
            .visible(self.rows.is_empty())
            .set_text(if self.inbox.loading_list {
                "Cargando chats…"
            } else if !self.query.is_empty() {
                "Sin coincidencias. Prueba otro nombre."
            } else if self.all {
                "No hay chats cargados. Pulsa l para cargar más."
            } else {
                "Al día. Pulsa Tab para ver todos tus chats."
            });
        self.w.search.visible(self.mode == Mode::Search);
        let choice = self.choice();
        self.w.chat.draw(app, &self.inbox, choice, self.mode);
        self.w.status.set_text(&self.inbox.status);
        self.draw_shortcuts(width, app.theme());
        match self.mode {
            Mode::List => self.w.list.focus(),
            Mode::History => self.w.chat.scroll.focus(),
            Mode::Search => self.w.search.focus(),
            Mode::Attach => self.w.chat.path.focus(),
            Mode::Compose => self.w.chat.editor.focus(),
        }
    }

    fn draw_shortcuts(&self, width: u16, theme: Theme) {
        // Show whole key/action pairs, in priority order, even on a narrow terminal.
        let mut remaining = width.saturating_sub(2) as usize;
        let mut spans = Vec::new();
        let mut hint = |key: &'static str, action: &'static str| {
            let gap = if spans.is_empty() { "" } else { "   " };
            let size = gap.len() + key.chars().count() + 1 + action.chars().count();
            if size <= remaining {
                remaining -= size;
                spans.push(format!("{gap}{key}").fg(theme.foreground));
                spans.push(format!(" {action}").fg(theme.muted));
            }
        };
        let other_view = if self.all { "pendientes" } else { "todos" };
        match self.mode {
            Mode::List => {
                hint("Enter", "abrir");
                hint("Tab", other_view);
                if self.inbox.active.is_some() && width < 96 {
                    hint("Esc", "retomar");
                }
                hint("/", "buscar");
                hint("q", "salir");
                hint("r", "responder");
                hint("l", "más");
                hint("↑↓", "elegir");
            }
            Mode::Search => {
                hint("Enter", "abrir");
                hint("Esc", "cancelar");
                hint("↑↓", "elegir");
            }
            Mode::Attach => {
                hint("Enter", "adjuntar");
                hint("Esc", "cancelar");
            }
            Mode::History => {
                hint("Esc", "bandeja");
                hint("↑↓", "leer");
                hint("u", "anteriores");
                hint("r", "responder");
                hint("n", "siguiente");
                hint("q", "salir");
            }
            Mode::Compose => {
                hint("Esc", "historial");
                if self.inbox.attachment().is_some() || self.importing() {
                    hint("Ctrl+X", "quitar foto");
                } else {
                    hint("Ctrl+V", "pegar");
                    hint("Ctrl+O", "foto");
                }
                hint("Ctrl+K", "buscar");
                hint("PgUp/PgDn", "leer");
                hint(
                    "Ctrl+R",
                    if self.inbox.replying {
                        "cancelar"
                    } else {
                        "responder"
                    },
                );
                hint(
                    if width < 76 { "Ctrl+J" } else { "Shift+Enter" },
                    "nueva línea",
                );
                hint("Tab", other_view);
            }
        }
        self.w.keys.set_text(spans);
    }
}

fn mount(app: &App, backend: Backend, resume: bool) -> Rc<RefCell<Screen>> {
    let state = Rc::new(RefCell::new(Screen {
        backend,
        inbox: Inbox::new(resume),
        w: Widgets::new(app),
        mode: Mode::List,
        all: true,
        rows: vec![],
        query: String::new(),
        reveal_target: false,
        import: None,
    }));
    let s = state.clone();
    app.on_key_capture(move |cx, key| {
        if key.kind == KeyEventKind::Release {
            cx.stop_propagation();
            cx.prevent_default();
            return;
        }
        let mut s = s.borrow_mut();
        if s.key(cx, key) {
            cx.stop_propagation();
            cx.prevent_default();
            s.pump();
            s.draw(cx);
        }
    });
    let s = state.clone();
    app.on_paste(move |cx, text| {
        let mut s = s.borrow_mut();
        if matches!(s.inbox.auth.phase, Phase::Password { checking: false }) {
            s.inbox
                .auth
                .secret
                .extend(text.chars().filter(|c| !c.is_control()));
            s.draw(cx);
        }
    });
    let s = state.clone();
    state.borrow().w.list.on_change(move |cx, _, _| {
        let mut s = s.borrow_mut();
        if s.mode != Mode::Search {
            s.focus(Mode::List);
        }
        s.draw(cx);
    });
    let s = state.clone();
    state.borrow().w.list.on_select(move |cx, index, _| {
        let mut s = s.borrow_mut();
        if let Some(&chat) = s.rows.get(index) {
            let find_mention = !s.all;
            s.open(chat, find_mention);
            s.pump();
            s.draw(cx);
        }
    });
    let s = state.clone();
    state.borrow().w.search.on_change(move |cx, text| {
        let mut s = s.borrow_mut();
        s.query = text.to_owned();
        s.draw(cx);
    });
    let s = state.clone();
    state
        .borrow()
        .w
        .chat
        .scroll
        .content_view()
        .on_resize(move |_, rect| {
            s.borrow_mut().w.chat.resized_history(rect.height);
        });
    let s = state.clone();
    state.borrow().w.chat.scroll.on_scroll(move |_, event| {
        if matches!(event.cause, ScrollCause::Wheel | ScrollCause::Pointer) {
            let mut s = s.borrow_mut();
            s.reveal_target = false;
            if event.position.1 <= 5.0 {
                s.load_older();
            }
        }
    });
    let s = state.clone();
    state.borrow().w.chat.editor.on_paste(move |cx, text| {
        let mut s = s.borrow_mut();
        if s.mode == Mode::Compose && s.import_path(text) {
            cx.prevent_default();
            cx.stop_propagation();
            s.draw(cx);
        }
    });
    let s = state.clone();
    state.borrow().w.chat.editor.on_change(move |_, text| {
        s.borrow_mut().inbox.edit_draft(text);
    });
    let s = state.clone();
    state.borrow().w.chat.editor.on_focus(move |cx, focused| {
        let mut s = s.borrow_mut();
        if focused && s.mode != Mode::Compose && s.w.chat.editor.is_focused() {
            s.focus(Mode::Compose);
            s.draw(cx);
        }
    });
    let s = state.clone();
    app.on_resize(move |cx, _, _| s.borrow_mut().draw(cx));
    let s = state.clone();
    app.set_interval(Duration::from_millis(80), move |cx| {
        let mut s = s.borrow_mut();
        // Wait for the first layout, including wrapped lines, before revealing a reply.
        if s.reveal_target && !s.inbox.loading {
            s.reveal_target = s.inbox.target.is_some_and(|id| !s.w.chat.reveal(id));
        }
        let imported = s.poll_import(cx);
        if s.pump() || imported {
            s.draw(cx);
        }
    });
    {
        let mut s = state.borrow_mut();
        s.pump();
        s.draw(app);
    }
    state
}

pub fn run(backend: Backend, resume: bool) -> opentui::Result<()> {
    let mut dark = Theme::dark();
    dark.accent = Color::hex(0x85d8ec);
    dark.highlight_bg = Color::hex(0x204355);
    dark.muted = Color::hex(0xa4b4c1);
    let mut light = Theme::light();
    light.muted = Color::hex(0x4f6070);
    light.accent = Color::hex(0x06654e);
    let options = AppOptions {
        tab_focus: false,
        copy_on_select: false,
        ..Default::default()
    }
    .with_themes(dark, light)
    .with_title("Malaak");
    let app = App::new(options)?;
    let _screen = mount(&app, backend, resume);
    app.run()
}
