use super::*;
use crate::{auth::Auth, demo::Demo};
use opentui::testing::{Capture, TestApp};
use serde_json::json;

fn fixture(app: &TestApp) -> Rc<RefCell<Screen>> {
    mount(app, Backend::Demo(Demo::new()), false)
}
fn auth_update(app: &TestApp, state: &Rc<RefCell<Screen>>, value: Value) {
    let mut s = state.borrow_mut();
    s.inbox
        .apply(&json!({"@type":"updateAuthorizationState", "authorization_state":value}));
    s.draw(app);
}

/// Decode the final OpenTUI cells with an independent scanner, including both
/// half-block orientation and the actual foreground/background colors.
fn scan(frame: &Capture) -> Vec<Vec<u8>> {
    const SCALE: usize = 5;
    let w = frame.width as usize * SCALE;
    let h = frame.height as usize * 2 * SCALE;
    let mut pixels = vec![0; w * h];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let x = i % w / SCALE;
        let y = i / w / SCALE;
        let cell = frame.cell(x as u32, (y / 2) as u32).unwrap();
        let ink = match cell.symbol.as_str() {
            "█" => true,
            "▀" => y.is_multiple_of(2),
            "▄" => !y.is_multiple_of(2),
            _ => false,
        };
        let color = if ink { cell.fg } else { cell.bg };
        *pixel = color.r;
    }
    quircs::Quirc::default()
        .identify(w, h, &pixels)
        .flatten()
        .filter_map(|code| code.decode().ok().map(|d| d.payload))
        .collect()
}

#[test]
fn qr_rotates_decodes_and_disappears_on_scan() {
    let app = TestApp::new(80, 24);
    let s = fixture(&app);
    let first = "tg://login?token=AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA";
    let second = "tg://login?token=ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";
    for link in [first, second] {
        auth_update(
            &app,
            &s,
            json!({"@type":"authorizationStateWaitOtherDeviceConfirmation","link":link}),
        );
        let frame = app.render();
        assert!(frame.text().contains("Dispositivos"));
        assert!(!frame.text().contains("tg://"));
        assert_eq!(scan(&frame), [link.as_bytes()]);
    }
    app.resize(32, 14);
    assert!(app.text().contains("Amplía"));
    assert!(scan(&app.render()).is_empty());
    app.resize(48, 25);
    assert_eq!(scan(&app.render()), [second.as_bytes()]);

    auth_update(&app, &s, json!({"@type":"authorizationStateWaitPassword"}));
    app.type_text("secreto");
    app.paste("-de-prueba");
    let frame = app.render();
    assert!(!frame.text().contains("secreto"));
    assert!(frame.text().contains("••••"));
    assert!(scan(&frame).is_empty());
    app.press("enter");
    assert!(s.borrow().inbox.auth.secret.is_empty());
    auth_update(&app, &s, json!({"@type":"authorizationStateReady"}));
    assert!(app.text().contains("Todos los chats"));
    assert!(!app.text().contains("••••"));
}

#[test]
fn auth_retries_correct_stage_and_resumes_existing_session() {
    let mut auth = Auth::new();
    let r = auth
        .transition(&json!({"@type":"authorizationStateWaitPhoneNumber"}))
        .unwrap();
    assert_eq!(r["@type"], "requestQrCodeAuthentication");
    assert_eq!(r["other_user_ids"], json!([]));
    auth.error("qr", &json!({"code":429}));
    assert!(auth.retry().is_some());
    auth.transition(&json!({"@type":"authorizationStateWaitPassword"}));
    auth.secret.push_str("clave-ficticia");
    assert_eq!(
        auth.submit_password().unwrap()["@type"],
        "checkAuthenticationPassword"
    );
    assert!(auth.submit_password().is_none());
    auth.error(
        "password",
        &json!({"code":400,"message":"PASSWORD_HASH_INVALID"}),
    );
    assert!(matches!(auth.phase, Phase::Password { checking: false }));
    assert!(auth.secret.is_empty());
    auth.secret.push_str("otra");
    assert!(auth.submit_password().is_some());
    assert!(
        auth.transition(&json!({"@type":"authorizationStateReady"}))
            .is_none()
    );
    assert!(matches!(auth.phase, Phase::Ready));
    auth.error("qr", &json!({"code":400}));
    assert!(matches!(auth.phase, Phase::Ready));
    auth.transition(&json!({"@type":"authorizationStateWaitOtherDeviceConfirmation","link":"https://example.org/"}));
    assert!(matches!(auth.phase, Phase::Failed { .. }));
}

#[test]
fn opening_a_chat_and_sending_keeps_the_multiline_editor_focused() {
    let app = TestApp::new(80, 24);
    let s = fixture(&app);
    assert!(app.text().contains("Todos los chats  ·  4"));
    app.press("enter");
    assert!(s.borrow().w.chat.editor.is_focused());
    assert!(app.text().contains("Escribe un mensaje"));
    app.type_text("La segunda.");
    app.press("shift+enter");
    app.type_text("¿Queda lista?");
    app.press("enter");
    assert!(app.text().contains("Mensaje enviado."));
    assert_eq!(
        s.borrow().inbox.messages.values().last().unwrap().text,
        "La segunda.\n¿Queda lista?"
    );
    assert!(s.borrow().w.chat.editor.is_focused());
    assert_eq!(s.borrow().w.chat.editor.text(), "");
    // Navigation shortcuts are regular text in the composer.
    app.type_text("r/n/q");
    app.feed(b"\n");
    app.paste("Dos\nlíneas");
    app.press("escape");
    assert!(app.text().contains("r/n/q"));
    app.press("r");
    assert_eq!(s.borrow().w.chat.editor.text(), "r/n/q\nDos\nlíneas");
    assert!(app.text().contains("Responder a"));
    app.press("enter");
    assert!(app.text().contains("Respuesta enviada."));
    assert!(!s.borrow().inbox.replying);
    assert!(s.borrow().w.chat.editor.is_focused());
    app.press("escape");
    app.press("n");
    assert!(app.text().contains("staging"));
}

#[test]
fn browsing_and_search_keep_the_open_chat_and_drafts_separate() {
    let app = TestApp::new(112, 30);
    let s = fixture(&app);
    app.press("r");
    app.type_text("Borrador para Ana");
    app.press("tab");
    app.press("down");
    let frame = app.text();
    assert!(frame.contains("Pendientes  ·  2"));
    assert!(frame.contains("Borrador para Ana"));
    assert!(frame.contains("Subí las dos portadas"));
    assert_eq!(s.borrow().inbox.active, Some(-1));
    app.press("escape");
    assert!(s.borrow().w.chat.editor.is_focused());
    app.press("ctrl+k");
    app.type_text("marta");
    assert!(app.text().contains("Marta"));
    assert!(app.text().contains("Borrador para Ana"));
    app.press("enter");
    assert_eq!(s.borrow().inbox.active, Some(13));
    assert_eq!(s.borrow().w.chat.editor.text(), "");
    app.type_text("Para Marta");
    app.resize(80, 24);
    app.press("tab");
    assert!(app.text().contains("Pendientes  ·  1"));
    app.press("escape");
    assert!(app.text().contains("Para Marta"));
    app.press("ctrl+k");
    app.type_text("diseño");
    app.press("enter");
    assert_eq!(s.borrow().w.chat.editor.text(), "Borrador para Ana");
    assert!(s.borrow().inbox.replying);
    app.press("ctrl+r");
    assert!(!s.borrow().inbox.replying);
    app.press("enter");
    assert!(app.text().contains("Mensaje enviado."));
    assert_eq!(s.borrow().inbox.drafts[&13].text, "Para Marta");
}

#[test]
fn history_scrolls_independently_of_the_composer() {
    let app = TestApp::new(80, 18);
    let s = fixture(&app);
    app.press("enter");
    let receive = |id: i64, text: &str| {
        let mut screen = s.borrow_mut();
        screen
            .inbox
            .apply(&json!({"@type":"updateNewMessage", "message":{
                "chat_id":-1, "id":id, "sender_id":{"user_id":11},
                "content":{"@type":"messageText","text":{"text":text}}
            }}));
        screen.draw(&app);
    };
    for i in 1..=8 {
        receive(50 + i, &format!("Línea {i}"));
    }
    let frame = app.render();
    assert!(frame.text().contains("Línea 8"));
    let bottom = s.borrow().w.chat.editor.rect().screen_y;
    app.press("pageup");
    app.press("pageup");
    app.type_text("Aquí sigo");
    let frame = app.render();
    assert!(!frame.text().contains("Línea 8"));
    assert!(frame.row(bottom as u32).contains("Aquí sigo"));
    assert!(s.borrow().w.chat.editor.is_focused());
    let position = s.borrow().w.chat.scroll.scroll_position();
    receive(59, "¿Sigues ahí?");
    assert!(!app.text().contains("¿Sigues ahí?"));
    assert_eq!(s.borrow().w.chat.scroll.scroll_position(), position);
    app.press("enter");
    let frame = app.render();
    assert!(frame.text().contains("¿Sigues ahí?"));
    assert!(frame.text().contains("Aquí sigo"));
    assert!(frame.row(bottom as u32).contains("Escribe un mensaje"));
}

#[test]
fn clicking_the_persistent_editor_returns_keyboard_input_to_the_open_chat() {
    let app = TestApp::new(110, 28);
    let s = fixture(&app);
    app.press("enter");
    app.press("tab");
    app.press("down");
    app.render();
    let rect = s.borrow().w.chat.editor.rect();
    app.click(rect.screen_x as u16, rect.screen_y as u16);
    app.type_text("respuesta");
    app.press("enter");
    assert_eq!(s.borrow().inbox.active, Some(-1));
    assert_eq!(
        s.borrow().inbox.messages.values().last().unwrap().text,
        "respuesta"
    );
}

#[test]
fn late_history_and_failed_deliveries_do_not_overwrite_another_chat() {
    let mut inbox = Inbox::new(false);
    let first = inbox.open(10, false).pop().unwrap()["@extra"].clone();
    let second = inbox.open(20, false).pop().unwrap()["@extra"].clone();
    inbox.apply(&json!({"@type":"messages","@extra":first,"messages":[{"id":88}]}));
    assert!(inbox.messages.is_empty());
    assert!(inbox.loading);
    inbox.apply(&json!({"@type":"messages","@extra":second,"messages":[{"id":3}]}));
    inbox.set_replying(true);
    inbox.edit_draft("borrador");
    let send = inbox.send_message().unwrap();
    assert_eq!(send["reply_to"]["message_id"], 3);
    assert!(inbox.send_message().is_none());
    inbox.apply(&json!({"@type":"message","@extra":send["@extra"],"id":91,"sending_state":{"@type":"messageSendingStatePending"}}));
    inbox.open(30, false);
    inbox.apply(&json!({"@type":"updateMessageSendFailed","old_message_id":91,"message":{"chat_id":20,"id":91}}));
    assert_eq!(inbox.drafts[&20].text, "borrador");
    assert!(!inbox.is_sending(20));
    assert!(inbox.messages.is_empty());
    assert!(inbox.status.is_empty());
}

#[test]
fn delivery_receipts_never_replace_the_next_draft() {
    for update in ["updateMessageSendSucceeded", "updateMessageSendFailed"] {
        let mut inbox = Inbox::new(false);
        let history = inbox.open(10, false).pop().unwrap();
        inbox.apply(&json!({"@type":"messages","@extra":history["@extra"],"messages":[{"id":3}]}));
        inbox.edit_draft("primero");
        let send = inbox.send_message().unwrap();
        assert!(send["reply_to"].is_null());
        assert!(inbox.draft_text().is_empty());
        inbox.edit_draft("segundo");
        inbox.apply(&json!({"@type":"message","@extra":send["@extra"],"id":91,"sending_state":{"@type":"messageSendingStatePending"}}));
        inbox.apply(&json!({"@type":update,"old_message_id":91,"message":{"chat_id":10,"id":92,"is_outgoing":true}}));
        assert_eq!(inbox.draft_text(), "segundo");
        assert!(!inbox.is_sending(10));
    }
}

#[test]
fn resume_restores_the_saved_chat_outside_the_first_page_unless_the_user_navigates() {
    let ready = json!({"@type":"updateAuthorizationState","authorization_state":{"@type":"authorizationStateReady"}});
    let mut original = Inbox::new(false);
    assert!(
        original
            .apply(&ready)
            .unwrap()
            .iter()
            .all(|r| r["@type"] != "getOption")
    );
    let id = -1001234567890_i64;
    let saved = original
        .open(id, false)
        .into_iter()
        .find(|r| r["@type"] == "setOption")
        .unwrap();

    for manual in [false, true] {
        let mut inbox = Inbox::new(true);
        let load = inbox
            .apply(&ready)
            .unwrap()
            .into_iter()
            .find(|r| r["@type"] == "getOption")
            .unwrap();
        assert_eq!(load["name"], saved["name"]);
        let mut value = saved["value"].clone();
        value["@extra"] = load["@extra"].clone();
        let request = inbox.apply(&value).unwrap().pop().unwrap();
        assert_eq!(request["chat_id"], id);
        if manual {
            inbox.open(13, false);
        }
        let requests = inbox
            .apply(&json!({"@type":"chat","id":id,"title":"Archivo",
            "@extra":request["@extra"]}))
            .unwrap();
        if manual {
            assert!(requests.is_empty());
            assert_eq!(inbox.active, Some(13));
        } else {
            assert_eq!(inbox.active, Some(id));
            assert_eq!(inbox.chats[&id].title, "Archivo");
            assert!(
                requests
                    .iter()
                    .any(|r| r["@type"] == "getChatHistory" && r["chat_id"] == id)
            );
        }
    }
}

#[test]
fn short_history_pages_continue_without_blocking_typing_or_repeating_the_cursor() {
    let mut inbox = Inbox::new(false);
    let initial = inbox.open(10, false).pop().unwrap();
    let page = |request: &Value, messages: Value| json!({"@type":"messages","@extra":request["@extra"],"messages":messages});
    let replies = inbox.apply(&page(&initial, json!([{"id":10}]))).unwrap();
    let next = replies
        .iter()
        .find(|r| r["@type"] == "getChatHistory")
        .unwrap();
    assert_eq!(next["from_message_id"], 10);
    assert!(inbox.older().is_none());
    inbox.edit_draft("En línea");
    assert!(inbox.send_message().is_some());
    inbox.edit_draft("Siguiente");
    let third = inbox
        .apply(&page(next, json!([{"id":10},{"id":9},{"id":8}])))
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(third["from_message_id"], 8);
    inbox.apply(&json!({"@type":"error","@extra":third["@extra"]}));
    let retry = inbox.older().unwrap();
    assert_eq!(retry["from_message_id"], 8);
    assert!(
        inbox
            .apply(&page(&retry, json!([{"id":8}])))
            .unwrap()
            .is_empty()
    );
    assert!(inbox.at_start && !inbox.loading);
    assert_eq!(inbox.messages.len(), 3);
    assert_eq!(inbox.target, Some(10));
    assert_eq!(inbox.draft_text(), "Siguiente");
}

#[test]
fn scrolling_to_the_first_loaded_message_fetches_older_history_in_place() {
    let app = TestApp::new(80, 24);
    let mut demo = Demo::new();
    for i in 1..=54 {
        demo.send(json!({"@type":"sendMessage","chat_id":13,
            "input_message_content":{"text":{"text":format!("Nota {i}\nSegunda línea")}}}));
    }
    let s = mount(&app, Backend::Demo(demo), false);
    app.press("ctrl+k");
    app.type_text("marta");
    app.press("enter");
    app.type_text("Sin perder el foco");
    assert!(app.text().contains("Nota 54"));
    assert_eq!(s.borrow().inbox.messages.len(), 40);
    for _ in 0..40 {
        app.press("pageup");
        app.render();
        if s.borrow().inbox.at_start {
            break;
        }
    }
    assert_eq!(s.borrow().inbox.messages.len(), 55);
    let visible = app.text();
    // The previous first row (15) can be partially scrolled off screen.
    assert!(visible.contains("Nota 16"), "{visible}");
    assert!(visible.contains("Sin perder el foco"));
    assert!(s.borrow().w.chat.editor.is_focused());
    app.press("escape");
    app.press("home");
    let start = app.text();
    assert!(
        start.contains("Inicio de la conversación") && start.contains("¿Comemos a las dos?"),
        "{start}"
    );
    app.press("end");
    assert!(app.text().contains("Nota 54"));
}

fn sample_photo() -> tempfile::NamedTempFile {
    let file = tempfile::Builder::new()
        .prefix("Mi foto ")
        .suffix(".png")
        .tempfile()
        .unwrap();
    let image = image::RgbImage::from_pixel(80, 48, image::Rgb([248, 30, 20]));
    image.save(file.path()).unwrap();
    file
}

fn has_picture(app: &TestApp) -> bool {
    let frame = app.render();
    (0..frame.height).any(|y| {
        (0..frame.width).any(|x| {
            let cell = frame.cell(x, y).unwrap();
            [cell.fg, cell.bg]
                .iter()
                .any(|c| c.r > 220 && c.g < 60 && c.b < 60)
        })
    })
}

#[test]
fn pasted_and_attached_photos_preview_send_and_reopen_with_the_caption() {
    let file = sample_photo();
    let path = file.path().to_str().unwrap();
    let app = TestApp::new(80, 24);
    let s = fixture(&app);
    let finish = || {
        assert!(app.wait_until(Duration::from_secs(3), || {
            app.advance(Duration::from_millis(90));
            !s.borrow().importing()
        }));
        assert!(s.borrow().w.chat.editor.is_focused());
        assert!(app.text().contains("Mi foto"), "{}", app.text());
        assert!(has_picture(&app));
    };
    app.press("enter");
    app.type_text("Portada");
    app.paste(&path.replace(' ', "\\ "));
    app.press("enter");
    assert_eq!(s.borrow().inbox.draft_text(), "Portada");
    finish();
    app.press("ctrl+x");
    assert!(!has_picture(&app));
    app.press("ctrl+o");
    assert!(s.borrow().w.chat.path.is_focused());
    app.paste(&format!("'{path}'"));
    app.press("enter");
    finish();
    app.press("enter");
    assert!(app.text().contains("Foto enviada."), "{}", app.text());
    assert_eq!(s.borrow().w.chat.editor.text(), "");
    assert!(has_picture(&app));
    for name in ["marta", "diseño"] {
        app.press("ctrl+k");
        app.type_text(name);
        app.press("enter");
        assert_eq!(has_picture(&app), name == "diseño");
    }
    assert!(app.text().contains("Portada"));
}

#[test]
fn failure_preserves_a_captionless_photo_until_retry_or_removal() {
    use crate::photos::{Attachment, Source};
    let file = sample_photo();
    let photo =
        Attachment::prepare(Source::Clipboard(std::fs::read(file.path()).unwrap())).unwrap();
    let mut inbox = Inbox::new(false);
    let history = inbox.open(10, false).pop().unwrap();
    inbox.apply(&json!({"@type":"messages","@extra":history["@extra"],"messages":[{"id":1}]}));
    inbox.set_replying(true);
    inbox.attach(Some(photo));
    let send = inbox.send_message().unwrap();
    assert_eq!(send["reply_to"]["message_id"], 1);
    let content = &send["input_message_content"];
    assert_eq!(content["@type"], "inputMessagePhoto");
    assert_eq!(content["caption"]["text"], "");
    let upload = std::path::Path::new(content["photo"]["path"].as_str().unwrap());
    assert_eq!(image::image_dimensions(upload).unwrap(), (80, 48));
    inbox.apply(&json!({"@type":"error","@extra":send["@extra"]}));
    assert!(inbox.attachment().is_some() && upload.exists());
    inbox.attach(None);
    assert!(!upload.exists() && file.path().exists());
}

#[test]
fn incoming_photos_download_one_preview_and_respect_spoilers() {
    let file = sample_photo();
    let app = TestApp::new(80, 24);
    let s = fixture(&app);
    app.press("enter");
    let mut content = json!({"@type":"messagePhoto","caption":{"text":"Foto recibida"},
    "photo":{"sizes":[
        {"width":1200,"height":800,"photo":{"id":6,"local":{"can_be_downloaded":true}}},
        {"width":320,"height":200,"photo":{"id":7,"local":{"can_be_downloaded":true}}}
    ]}});
    {
        let mut screen = s.borrow_mut();
        screen
            .inbox
            .apply(&json!({"@type":"updateNewMessage","message":{
            "id":60,"chat_id":-1,"content":content}}));
        let requests = screen.inbox.photo_requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["file_id"], 7);
        assert!(screen.inbox.photo_requests().is_empty());
        screen
            .inbox
            .apply(&json!({"@type":"updateFile","file":{"id":7,"local":{
            "is_downloading_completed":true,"path":file.path()}}}));
        screen.draw(&app);
    }
    assert!(has_picture(&app));
    assert!(app.text().contains("Foto recibida"));
    content["has_spoiler"] = json!(true);
    {
        let mut screen = s.borrow_mut();
        screen
            .inbox
            .apply(&json!({"@type":"updateMessageContent","chat_id":-1,
            "message_id":60,"new_content":content}));
        assert!(screen.inbox.photo_requests().is_empty());
        screen.draw(&app);
    }
    assert!(!has_picture(&app));
}
