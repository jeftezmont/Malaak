use serde_json::{Value, json};
use std::collections::VecDeque;
use tempfile::TempPath;

struct Thread {
    id: i64,
    title: &'static str,
    direct: bool,
    unread: i64,
    mentions: i64,
    items: Vec<Value>,
}

pub struct Demo {
    threads: Vec<Thread>,
    queue: VecDeque<Value>,
    loaded: bool,
    next_id: i64,
    photos: Vec<TempPath>,
}

fn message(chat: i64, id: i64, sender: i64, text: &str, outgoing: bool) -> Value {
    json!({"@type":"message", "id":id,"chat_id":chat,"date":1796371200 + id * 60,
        "sender_id":{"@type":"messageSenderUser","user_id":sender},"is_outgoing":outgoing,
        "content":{"@type":"messageText","text":{"@type":"formattedText","text":text}}})
}

impl Demo {
    pub fn new() -> Self {
        let threads = vec![
            Thread {
                id: -1,
                title: "Diseño",
                direct: false,
                unread: 3,
                mentions: 1,
                items: vec![
                    message(
                        -1,
                        10,
                        11,
                        "Subí las dos portadas. La segunda tiene el título más grande.",
                        false,
                    ),
                    message(
                        -1,
                        11,
                        1,
                        "Me gusta cómo se lee la segunda en pequeño.",
                        true,
                    ),
                    message(-1, 12, 11, "¿Publicamos esta portada o la anterior?", false),
                ],
            },
            Thread {
                id: -2,
                title: "Backend",
                direct: false,
                unread: 1,
                mentions: 1,
                items: vec![
                    message(-2, 20, 1, "Avísame cuando esté el cambio en staging.", true),
                    message(-2, 21, 12, "Ya quedó en staging. ¿Lo pruebas?", false),
                ],
            },
            Thread {
                id: 13,
                title: "Marta",
                direct: true,
                unread: 1,
                mentions: 0,
                items: vec![message(13, 30, 13, "¿Comemos a las dos?", false)],
            },
            Thread {
                id: 14,
                title: "Mensajes guardados",
                direct: true,
                unread: 0,
                mentions: 0,
                items: vec![message(
                    14,
                    40,
                    1,
                    "Lista para mañana: revisar la portada y probar el buscador.",
                    true,
                )],
            },
        ];
        let mut queue = VecDeque::from([
            json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateReady"}}),
        ]);
        for (id, name) in [(1, "Tú"), (11, "Ana"), (12, "Leo"), (13, "Marta")] {
            queue.push_back(json!({"@type":"updateUser","user":{"id":id,"first_name":name}}));
        }
        Self {
            threads,
            queue,
            loaded: false,
            next_id: 100,
            photos: Vec::new(),
        }
    }
    pub fn receive(&mut self) -> Option<Value> {
        self.queue.pop_front()
    }

    pub fn send(&mut self, r: Value) {
        let kind = r["@type"].as_str().unwrap_or("");
        if kind == "loadChats" {
            if !self.loaded {
                for (i, t) in self.threads.iter().enumerate() {
                    self.queue.push_back(json!({"@type":"updateNewChat","chat":{
                        "id":t.id,"title":t.title,"type":{"@type":if t.direct {"chatTypePrivate"} else {"chatTypeBasicGroup"}},
                        "last_message":t.items.last(),"unread_count":t.unread,"unread_mention_count":t.mentions,
                        "positions":[{"list":{"@type":"chatListMain"},"order":(100-i).to_string()}]}}));
                }
            }
            self.loaded = true;
            self.queue
                .push_back(json!({"@type":"error","code":404,"@extra":"list"}));
            return;
        }
        let Some(index) = self.threads.iter().position(|t| r["chat_id"] == t.id) else {
            return;
        };
        let t = &mut self.threads[index];
        match kind {
            "searchChatMessages" => self.queue.push_back(json!({"@type":"foundChatMessages","@extra":r["@extra"],"messages":[t.items.last()]})),
            "getChatHistory" => {
                let from = r["from_message_id"].as_i64().unwrap_or(0);
                let offset = r["offset"].as_i64().unwrap_or(0);
                let limit = r["limit"].as_u64().unwrap_or(40) as usize;
                // Model TDLib returning only the cached last message on first open.
                let items: Vec<_> = t.items.iter().rev().filter(|m| from == 0 || offset < 0 || m["id"].as_i64() < Some(from))
                    .take(if from == 0 { 1 } else { limit }).collect();
                self.queue.push_back(json!({"@type":"messages","@extra":r["@extra"],"messages":items}));
            }
            "viewMessages" => {
                t.unread = 0; t.mentions = 0;
                self.queue.push_back(json!({"@type":"updateChatReadInbox","chat_id":t.id,"unread_count":0}));
                self.queue.push_back(json!({"@type":"updateChatUnreadMentionCount","chat_id":t.id,"unread_mention_count":0}));
            }
            "sendMessage" => {
                self.next_id += 1;
                let content = &r["input_message_content"];
                let mut m = message(t.id, self.next_id, 1, content["text"]["text"].as_str().unwrap_or(""), true);
                if content["@type"] == "inputMessagePhoto" {
                    let Some((photo, file)) = demo_photo(content) else {
                        self.queue.push_back(json!({"@type":"error","@extra":r["@extra"]}));
                        return;
                    };
                    self.photos.push(file);
                    m["content"] = photo;
                }
                m["date"] = json!(chrono::Local::now().timestamp());
                t.items.push(m.clone());
                self.queue.push_back(json!({"@type":"updateChatLastMessage","chat_id":t.id,"last_message":m,
                    "positions":[{"list":{"@type":"chatListMain"},"order":self.next_id.to_string()}]}));
                m["@extra"] = r["@extra"].clone();
                self.queue.push_back(m);
            }
            _ => {}
        }
    }
}

// Keep a small local version when the simulated upload finishes, just as
// Telegram would return a cached size on reopening the conversation.
fn demo_photo(content: &Value) -> Option<(Value, TempPath)> {
    let image = image::open(content["photo"]["path"].as_str()?)
        .ok()?
        .thumbnail(480, 480);
    let mut file = tempfile::Builder::new().suffix(".jpg").tempfile().ok()?;
    image.write_to(&mut file, image::ImageFormat::Jpeg).ok()?;
    let local = json!({"path":file.path(),"is_downloading_completed":true});
    Some((
        json!({"@type":"messagePhoto","caption":content["caption"],"photo":{"sizes":[{
            "width":image.width(),"height":image.height(),"photo":{"local":local}
        }]}}),
        file.into_temp_path(),
    ))
}
