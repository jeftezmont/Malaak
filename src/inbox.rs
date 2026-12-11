use crate::auth::{Auth, Phase};
use crate::photos::{Attachment, Photo};
use chrono::{DateTime, Datelike, Local};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

const HISTORY_PAGE: usize = 40;
// TDLib stores application options prefixed with 'x' in its local session database.
const LAST_CHAT: &str = "x_malaak_last_chat";

fn number(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0)
}

pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

fn body(content: &Value) -> String {
    if let Some(text) = content["text"]["text"].as_str() {
        return clean(text);
    }
    let kind = match content["@type"].as_str() {
        Some("messagePhoto") => "Foto",
        Some("messageVideo") => "Vídeo",
        Some("messageVoiceNote") => "Nota de voz",
        Some("messageSticker") => "Sticker",
        Some("messageDocument") => "Archivo",
        _ => "Mensaje sin vista previa",
    };
    match content["caption"]["text"]
        .as_str()
        .filter(|text| !text.is_empty())
    {
        Some(caption) => format!("[{kind}] {}", clean(caption)),
        None => format!("[{kind}]"),
    }
}

#[derive(Clone)]
pub struct Message {
    pub id: i64,
    pub sender: i64,
    pub outgoing: bool,
    pub text: String,
    pub photo: Option<Photo>,
    pub date: i64,
    pub delivery: &'static str,
}
impl Message {
    fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            id: v["id"].as_i64()?,
            sender: v["sender_id"]["user_id"]
                .as_i64()
                .unwrap_or_else(|| number(&v["sender_id"]["chat_id"])),
            outgoing: v["is_outgoing"] == true,
            text: body(&v["content"]),
            photo: Photo::parse(&v["content"]),
            date: number(&v["date"]),
            delivery: match v["sending_state"]["@type"].as_str() {
                Some("messageSendingStatePending") => " · enviando",
                Some("messageSendingStateFailed") => " · no enviado",
                _ => "",
            },
        })
    }
    pub fn time(&self) -> String {
        DateTime::from_timestamp(self.date, 0)
            .map(|t| {
                let local = t.with_timezone(&Local);
                let format = if local.year() == Local::now().year() {
                    "%d/%m %H:%M"
                } else {
                    "%d/%m/%Y %H:%M"
                };
                local.format(format).to_string()
            })
            .unwrap_or_default()
    }
}

pub struct Chat {
    pub id: i64,
    pub title: String,
    pub last: Option<Message>,
    direct: bool,
    order: i64,
    unread: i64,
    mentions: i64,
}
impl Chat {
    fn parse(c: &Value) -> Self {
        Self {
            id: number(&c["id"]),
            title: clean(c["title"].as_str().unwrap_or("Chat")).replace('\n', " "),
            direct: matches!(
                c["type"]["@type"].as_str(),
                Some("chatTypePrivate" | "chatTypeSecret")
            ),
            last: Message::parse(&c["last_message"]),
            order: Self::main_order(&c["positions"]),
            unread: number(&c["unread_count"]),
            mentions: number(&c["unread_mention_count"]),
        }
    }

    fn main_order(positions: &Value) -> i64 {
        positions
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["list"]["@type"] == "chatListMain")
            .map(|p| number(&p["order"]))
            .unwrap_or(0)
    }
    pub fn pending(&self) -> bool {
        self.has_mention() || (self.direct && self.unread > 0)
    }
    fn has_mention(&self) -> bool {
        self.mentions > 0
    }
    pub fn marker(&self) -> &'static str {
        if self.has_mention() {
            "@"
        } else if self.direct && self.unread > 0 {
            "●"
        } else {
            "·"
        }
    }
}

#[derive(Default)]
pub struct Draft {
    pub text: String,
    photo: Option<Attachment>,
    target: Option<i64>,
}

struct PendingSend {
    message_id: Option<i64>,
    draft: Draft,
}

pub struct Inbox {
    pub auth: Auth,
    pub chats: HashMap<i64, Chat>,
    pub active: Option<i64>,
    pub messages: BTreeMap<i64, Message>,
    pub target: Option<i64>,
    pub replying: bool,
    pub drafts: HashMap<i64, Draft>,
    pub status: String,
    pub loading: bool,
    pub loading_list: bool,
    pub resume: bool,
    users: HashMap<i64, String>,
    sending: HashMap<i64, PendingSend>,
    requested_photos: HashMap<i64, Option<Photo>>,
    generation: u64,
    pub at_start: bool,
    history_ready: bool,
}

impl Inbox {
    pub fn new(resume: bool) -> Self {
        Self {
            auth: Auth::new(),
            chats: Default::default(),
            active: None,
            messages: Default::default(),
            target: None,
            replying: false,
            drafts: Default::default(),
            status: String::new(),
            loading: false,
            loading_list: false,
            resume,
            users: Default::default(),
            sending: Default::default(),
            requested_photos: Default::default(),
            generation: 0,
            at_start: false,
            history_ready: false,
        }
    }
    pub fn rows(&self, all: bool, query: &str) -> Vec<i64> {
        let needle = query.trim().to_lowercase();
        let mut rows: Vec<_> = self
            .chats
            .values()
            .filter(|c| c.order > 0 && (all || c.pending()))
            .filter(|c| {
                needle.is_empty()
                    || c.title.to_lowercase().contains(&needle)
                    || c.last
                        .as_ref()
                        .is_some_and(|m| m.text.to_lowercase().contains(&needle))
            })
            .collect();
        rows.sort_unstable_by_key(|c| std::cmp::Reverse((c.order, c.id)));
        rows.into_iter().map(|c| c.id).collect()
    }
    pub fn author(&self, message: &Message) -> &str {
        if message.outgoing {
            return "Tú";
        }
        self.users
            .get(&message.sender)
            .map(String::as_str)
            .or_else(|| self.chats.get(&message.sender).map(|c| c.title.as_str()))
            .unwrap_or("Remitente")
    }
    fn tag(&self, op: &str) -> Value {
        json!({"op":op, "chat":self.active, "generation":self.generation})
    }
    fn history(&self, from: i64, offset: i32, op: &str, remaining: usize) -> Value {
        let mut extra = self.tag(op);
        extra["from"] = json!(from);
        extra["remaining"] = json!(remaining);
        // Allow space for the cursor if TDLib includes it in the next page.
        let limit = (remaining + usize::from(op == "older")).min(HISTORY_PAGE);
        json!({"@type":"getChatHistory","chat_id":self.active,"from_message_id":from,
            "offset":offset,"limit":limit,"only_local":false,"@extra":extra})
    }
    fn first_page(&self) -> Value {
        match self.target {
            Some(target) => self.history(target, -5, "history", HISTORY_PAGE),
            None => self.history(0, 0, "history", HISTORY_PAGE),
        }
    }
    fn leave(&mut self) -> Option<Value> {
        let id = self.active.take()?;
        self.messages.clear();
        self.requested_photos.clear();
        self.target = None;
        self.loading = false;
        self.status.clear();
        Some(json!({"@type":"closeChat","chat_id":id}))
    }
    pub fn set_replying(&mut self, replying: bool) {
        self.replying = replying && (self.target.is_some() || !self.history_ready);
        if let Some(chat) = self.active
            && let Some(draft) = self.drafts.get_mut(&chat)
        {
            draft.target = self.target.filter(|_| self.replying);
        }
    }
    pub fn draft_text(&self) -> &str {
        self.active
            .and_then(|id| self.drafts.get(&id))
            .map_or("", |draft| draft.text.as_str())
    }
    pub fn attachment(&self) -> Option<&Attachment> {
        self.drafts.get(&self.active?)?.photo.as_ref()
    }

    pub fn attach(&mut self, photo: Option<Attachment>) {
        let Some(id) = self.active else { return };
        let draft = self.drafts.entry(id).or_default();
        draft.photo = photo;
        draft.target = self.target.filter(|_| self.replying);
        if draft.photo.is_none() && draft.text.is_empty() {
            self.drafts.remove(&id);
        }
        self.status.clear();
    }

    pub fn edit_draft(&mut self, text: &str) {
        let Some(id) = self.active else {
            return;
        };
        if text.is_empty() && self.attachment().is_none() {
            self.drafts.remove(&id);
        } else {
            let draft = self.drafts.entry(id).or_default();
            text.clone_into(&mut draft.text);
            draft.target = self.target.filter(|_| self.replying);
        }
    }
    pub fn show_context(&self, find_mention: bool) -> bool {
        self.target.is_some()
            || (find_mention
                && self
                    .active
                    .and_then(|id| self.chats.get(&id))
                    .is_some_and(Chat::has_mention))
    }
    pub fn open(&mut self, id: i64, find_mention: bool) -> Vec<Value> {
        self.resume = false;
        let mut requests: Vec<_> = self.leave().into_iter().collect();
        self.active = Some(id);
        self.generation += 1;
        self.target = self.drafts.get(&id).and_then(|d| d.target);
        self.replying = self.target.is_some();
        self.loading = true;
        self.at_start = false;
        self.history_ready = false;
        self.status.clear();
        requests.push(json!({"@type":"openChat","chat_id":id}));
        requests.push(json!({"@type":"setOption","name":LAST_CHAT,
            "value":{"@type":"optionValueInteger","value":id.to_string()}}));
        if self.target.is_none() && self.show_context(find_mention) {
            requests.push(json!({"@type":"searchChatMessages","chat_id":id,"query":"",
                "from_message_id":0,"offset":0,"limit":1,"filter":{"@type":"searchMessagesFilterUnreadMention"},
                "@extra":self.tag("mention")}));
        } else {
            requests.push(self.first_page());
        }
        requests
    }
    pub fn older(&mut self) -> Option<Value> {
        if self.loading || self.active.is_none() || self.at_start {
            return None;
        }
        self.loading = true;
        if !self.history_ready || self.messages.is_empty() {
            return Some(self.first_page());
        }
        Some(self.history(
            self.messages.keys().next().copied().unwrap_or(0),
            0,
            "older",
            HISTORY_PAGE,
        ))
    }
    pub fn is_sending(&self, chat: i64) -> bool {
        self.sending.contains_key(&chat)
    }

    pub fn send_message(&mut self) -> Option<Value> {
        let id = self.active?;
        let draft = self.drafts.get(&id)?;
        let text = draft.text.trim();
        if text.is_empty() && draft.photo.is_none() {
            return None;
        }
        if self.loading && !self.history_ready {
            self.status = "Espera a que se cargue el contexto antes de enviar.".into();
            return None;
        }
        if !self.history_ready {
            self.status = "Primero carga la conversación: Esc y luego u para reintentar.".into();
            return None;
        }
        if self.is_sending(id) {
            self.status = "Enviando el anterior. Pulsa Enter cuando termine.".into();
            return None;
        }
        let limit = if draft.photo.is_some() { 1024 } else { 4096 };
        if text.encode_utf16().count() > limit {
            self.status = format!("El texto supera el límite de {limit} caracteres.");
            return None;
        }
        let reply_to = draft
            .target
            .map(|m| json!({"@type":"inputMessageReplyToMessage","message_id":m}));
        let formatted = json!({"@type":"formattedText","text":text,"entities":[]});
        let content = match &draft.photo {
            Some(photo) => photo.content(formatted),
            None => json!({"@type":"inputMessageText","text":formatted}),
        };
        let request = json!({"@type":"sendMessage","chat_id":id,"reply_to":reply_to,
            "input_message_content":content,
            "@extra":{"op":"send","chat":id}});
        // A receipt for this message must never clear the next text being typed.
        let draft = self.drafts.remove(&id)?;
        self.sending.insert(
            id,
            PendingSend {
                message_id: None,
                draft,
            },
        );
        self.replying = false;
        self.status = "Enviando…".into();
        Some(request)
    }
    fn finish_send(&mut self, chat: i64, success: bool) {
        let Some(pending) = self.sending.remove(&chat) else {
            return;
        };
        let note = if success {
            if pending.draft.photo.is_some() {
                "Foto enviada."
            } else if pending.draft.target.is_some() {
                "Respuesta enviada."
            } else {
                "Mensaje enviado."
            }
        } else if let std::collections::hash_map::Entry::Vacant(slot) = self.drafts.entry(chat) {
            if self.active == Some(chat) {
                self.target = pending.draft.target.or(self.target);
                self.replying = pending.draft.target.is_some();
            }
            slot.insert(pending.draft);
            "No se envió. Pulsa Enter para reintentar."
        } else {
            "No se envió el anterior. Se conservó el nuevo borrador."
        };
        if self.active == Some(chat) {
            self.status = note.into();
        }
    }
    fn list_request(&self) -> Value {
        json!({"@type":"loadChats","chat_list":{"@type":"chatListMain"},"limit":100,"@extra":"list"})
    }

    pub fn photo_requests(&mut self) -> Vec<Value> {
        let mut requests = Vec::new();
        let extra = self.tag("photo");
        for message in self.messages.values_mut().rev() {
            let Some(Photo::Remote(id)) = message.photo else {
                continue;
            };
            let cached = self.requested_photos.entry(id).or_insert_with(|| {
                requests.push(Photo::download(id, extra.clone()));
                None
            });
            if let Some(local) = cached {
                message.photo = Some(local.clone());
            }
        }
        requests
    }

    fn update_photo(&mut self, file: &Value) -> bool {
        let id = number(&file["id"]);
        let Some(cached) = self.requested_photos.get_mut(&id) else {
            return false;
        };
        let Some(local) = Photo::local(file) else {
            return false;
        };
        *cached = Some(local.clone());
        let mut changed = false;
        for message in self.messages.values_mut() {
            if message.photo == Some(Photo::Remote(id)) {
                message.photo = Some(local.clone());
                changed = true;
            }
        }
        changed
    }

    fn sent_preview(&self, chat: i64) -> Option<Photo> {
        self.sending
            .get(&chat)?
            .draft
            .photo
            .as_ref()
            .map(|p| p.preview.clone())
    }

    /// Returns requests generated by a TDLib event; late replies are scoped by chat and generation.
    pub fn apply(&mut self, v: &Value) -> Option<Vec<Value>> {
        let kind = v["@type"].as_str().unwrap_or("");
        let extra = &v["@extra"];
        if !extra.is_null() {
            return Some(self.response(v, kind, extra));
        }
        let chat_id = number(&v["chat_id"]);
        match kind {
            "updateFile" => return self.update_photo(&v["file"]).then(Vec::new),
            "updateAuthorizationState" => {
                let request = self.auth.transition(&v["authorization_state"]);
                if matches!(self.auth.phase, Phase::Ready) {
                    self.loading_list = true;
                    let mut requests = vec![self.list_request()];
                    if self.resume {
                        requests.push(
                            json!({"@type":"getOption","name":LAST_CHAT,"@extra":"last_chat"}),
                        );
                    }
                    return Some(requests);
                }
                return Some(request.into_iter().collect());
            }
            "updateUser" => {
                let u = &v["user"];
                let name = format!(
                    "{} {}",
                    u["first_name"].as_str().unwrap_or(""),
                    u["last_name"].as_str().unwrap_or("")
                );
                self.users
                    .insert(number(&u["id"]), clean(name.trim()).replace('\n', " "));
            }
            "updateConnectionState"
                if matches!(self.auth.phase, Phase::Scan(_))
                    && matches!(
                        v["state"]["@type"].as_str(),
                        Some(
                            "connectionStateWaitingForNetwork"
                                | "connectionStateConnecting"
                                | "connectionStateConnectingToProxy"
                        )
                    ) =>
            {
                self.auth.phase = Phase::WaitingQr;
                self.auth.note = "Sin conexión. Esperando un nuevo QR de Telegram…".into();
            }
            "updateNewChat" => {
                let chat = Chat::parse(&v["chat"]);
                self.chats.insert(chat.id, chat);
            }
            "updateChatReadInbox"
            | "updateChatUnreadMentionCount"
            | "updateMessageMentionRead"
            | "updateChatTitle"
            | "updateChatPosition"
            | "updateChatLastMessage"
            | "updateChatDraftMessage" => {
                if let Some(c) = self.chats.get_mut(&chat_id) {
                    match kind {
                        "updateChatReadInbox" => c.unread = number(&v["unread_count"]),
                        "updateChatUnreadMentionCount" | "updateMessageMentionRead" => {
                            c.mentions = number(&v["unread_mention_count"])
                        }
                        "updateChatTitle" => {
                            c.title =
                                clean(v["title"].as_str().unwrap_or("Chat")).replace('\n', " ")
                        }
                        "updateChatPosition" => {
                            if v["position"]["list"]["@type"] == "chatListMain" {
                                c.order = number(&v["position"]["order"]);
                            }
                        }
                        _ => {
                            c.order = Chat::main_order(&v["positions"]);
                            if kind == "updateChatLastMessage" {
                                c.last = Message::parse(&v["last_message"]);
                            }
                        }
                    }
                }
            }
            "updateNewMessage" | "updateMessageSendSucceeded" | "updateMessageSendFailed" => {
                let raw = &v["message"];
                let chat = number(&raw["chat_id"]);
                let old = number(&v["old_message_id"]);
                let receipt =
                    old != 0 && self.sending.get(&chat).and_then(|p| p.message_id) == Some(old);
                if self.active == Some(chat)
                    && let Some(mut message) = Message::parse(raw)
                {
                    if receipt && let Some(preview) = self.sent_preview(chat) {
                        message.photo = Some(preview);
                    }
                    if !message.outgoing && !self.replying && self.history_ready {
                        self.target = Some(message.id);
                    }
                    self.messages.remove(&old);
                    self.messages.insert(message.id, message);
                }
                if receipt {
                    self.finish_send(chat, kind == "updateMessageSendSucceeded");
                }
            }
            "updateMessageContent" if self.active == Some(chat_id) => {
                if let Some(m) = self.messages.get_mut(&number(&v["message_id"])) {
                    m.text = body(&v["new_content"]);
                    m.photo = Photo::parse(&v["new_content"]);
                }
            }
            "updateDeleteMessages" if self.active == Some(chat_id) => {
                for id in v["message_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                {
                    self.messages.remove(&id);
                    if self.target == Some(id) {
                        self.target = None;
                        self.set_replying(false);
                    }
                }
            }
            _ => return None,
        }
        Some(vec![])
    }

    fn response(&mut self, v: &Value, kind: &str, extra: &Value) -> Vec<Value> {
        if let Some(label) = extra.as_str() {
            if label == "last_chat" && self.resume {
                let id = number(&v["value"]);
                if kind == "optionValueInteger" && id != 0 {
                    // The saved conversation may be outside the first page of chats.
                    return vec![json!({"@type":"getChat","chat_id":id,"@extra":"resume"})];
                }
                self.resume = false;
            } else if label == "resume" && self.resume {
                self.resume = false;
                if kind == "chat" && number(&v["id"]) != 0 {
                    let chat = Chat::parse(v);
                    let id = chat.id;
                    self.chats.insert(id, chat);
                    return self.open(id, false);
                }
                self.status = "El último chat ya no está disponible.".into();
            } else if label == "list" {
                self.loading_list = false;
                if kind == "error" && v["code"] != 404 {
                    self.status =
                        "No se pudieron cargar los chats. Pulsa l para reintentar.".into();
                }
            } else if kind == "error" {
                self.auth.error(label, v);
            }
            return vec![];
        }
        let chat = number(&extra["chat"]);
        let op = extra["op"].as_str().unwrap_or("");
        if op == "send" {
            if kind == "message" {
                let id = number(&v["id"]);
                if self.active == Some(chat)
                    && let Some(mut m) = Message::parse(v)
                {
                    if let Some(preview) = self.sent_preview(chat) {
                        m.photo = Some(preview);
                    }
                    self.messages.insert(id, m);
                }
                match v["sending_state"]["@type"].as_str() {
                    Some("messageSendingStatePending") => {
                        if let Some(pending) = self.sending.get_mut(&chat) {
                            pending.message_id = Some(id);
                        }
                    }
                    Some("messageSendingStateFailed") => self.finish_send(chat, false),
                    _ => self.finish_send(chat, true),
                }
            } else {
                self.finish_send(chat, false);
            }
            return vec![];
        }
        if Some(chat) != self.active || extra["generation"].as_u64() != Some(self.generation) {
            return vec![];
        }
        if op == "photo" {
            if kind == "file" {
                self.update_photo(v);
            }
            return vec![];
        }
        if op == "mention" {
            self.target = v["messages"].get(0).and_then(|m| m["id"].as_i64());
            return vec![self.first_page()];
        }
        if !matches!(op, "history" | "older") {
            return vec![];
        }
        self.history_response(v, extra, chat, op == "history")
    }

    fn history_response(&mut self, v: &Value, extra: &Value, chat: i64, first: bool) -> Vec<Value> {
        const ERROR: &str = "Error al cargar el historial. Pulsa PgUp para reintentar.";
        let from = number(&extra["from"]);
        // A deleted mention or reply target must not leave the whole chat empty.
        if first
            && from != 0
            && (v["code"] == 404 || v["messages"].as_array().is_some_and(Vec::is_empty))
        {
            return vec![self.history(0, 0, "history", HISTORY_PAGE)];
        }
        self.loading = false;
        if v["@type"] != "messages" {
            self.status = ERROR.into();
            return vec![];
        }
        if self.status == ERROR {
            self.status.clear();
        }
        let remaining = extra["remaining"].as_u64().unwrap_or(HISTORY_PAGE as u64) as usize;
        let mut added = 0;
        let mut oldest = None;
        for m in v["messages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Message::parse)
        {
            if m.id == 0 || (!first && m.id >= from) {
                continue;
            }
            oldest = Some(oldest.map_or(m.id, |id: i64| id.min(m.id)));
            // Don't replace a live edit or an already downloaded photo with a cached result.
            if let std::collections::btree_map::Entry::Vacant(slot) = self.messages.entry(m.id) {
                slot.insert(m);
                added += 1;
                if added == remaining {
                    break;
                }
            }
        }
        // TDLib can return just the cached last message. Keep fetching while
        // the cursor advances, with a bounded budget per user scroll.
        self.at_start = oldest.is_none();
        let continuation = oldest.filter(|_| added < remaining);
        self.loading = continuation.is_some();
        let mut requests = Vec::new();
        if first || self.target.is_none() {
            if !self
                .target
                .is_some_and(|id| self.messages.contains_key(&id))
            {
                if self.drafts.get(&chat).is_some_and(|d| d.target.is_some()) {
                    self.target = None;
                    self.set_replying(false);
                    self.status = "Sin original. Se enviará como mensaje nuevo.".into();
                } else {
                    self.target = self
                        .messages
                        .values()
                        .rev()
                        .find(|m| !m.outgoing)
                        .map(|m| m.id);
                }
            }
            // If the cached message is ours, an explicit reply may still
            // need the first incoming message from the rest of this page.
            self.history_ready = !self.replying || self.target.is_some() || !self.loading;
            if self.history_ready {
                self.set_replying(self.replying);
            }
            if let Some(id) = self.target {
                requests.push(
                    json!({"@type":"viewMessages","chat_id":chat,"message_ids":[id],
                    "source":{"@type":"messageSourceChatHistory"},"force_read":true}),
                );
            }
        }
        if let Some(cursor) = continuation {
            requests.push(self.history(cursor, 0, "older", remaining - added));
        }
        requests
    }

    pub fn load_more_chats(&mut self) -> Option<Value> {
        if self.loading_list {
            return None;
        }
        self.loading_list = true;
        Some(self.list_request())
    }
}
