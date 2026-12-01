use nyagram::api::*;
use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

async fn server(status: u16, response: Value) -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            let n = socket.read(&mut chunk).await.unwrap();
            if n == 0 {
                break;
            }
            bytes.extend_from_slice(&chunk[..n]);
            if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                let header = String::from_utf8_lossy(&bytes[..end]);
                let len: usize = header
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|n| n.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                if bytes.len() >= end + 4 + len {
                    break;
                }
            }
        }
        let body = response.to_string();
        socket.write_all(format!("HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        String::from_utf8(bytes).unwrap()
    });
    (url, task)
}
#[tokio::test]
async fn sends_typed_request_and_decodes_message() {
    let (url, task) = server(200, json!({"ok":true,"result":{"message_id":1,"date":1,"chat":{"id":42,"type":"private"},"text":"hi","future_field":true}})).await;
    let bot = Bot::with_base_url("1:secret", url).unwrap();
    let message = bot
        .execute(
            methods::SendMessage::new("hi".into())
                .chat_id(42)
                .parse_mode("HTML")
                .disable_notification(true),
        )
        .await
        .unwrap();
    assert_eq!(message.chat.id, 42);
    let request = task.await.unwrap();
    assert!(request.starts_with("POST /bot1:secret/sendMessage "));
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"chat_id":42,"text":"hi","parse_mode":"HTML","disable_notification":true})
    );
    assert!(!format!("{bot:?}").contains("secret"));
}

#[tokio::test]
async fn personal_chat_messages_decode_as_an_array() {
    let (url, task) = server(
        200,
        json!({"ok":true,"result":[
            {"message_id":1,"date":1,"chat":{"id":42,"type":"private"}},
            {"message_id":2,"date":1,"chat":{"id":42,"type":"private"}}
        ]}),
    )
    .await;
    let bot = Bot::with_base_url("1:secret", url).unwrap();
    let messages = bot
        .execute(methods::GetUserPersonalChatMessages::new(42, 2))
        .await
        .unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].message_id, 2);
    let request = task.await.unwrap();
    assert!(request.starts_with("POST /bot1:secret/getUserPersonalChatMessages "));
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body, json!({"user_id":42,"limit":2}));
}
#[tokio::test]
async fn telegram_errors_preserve_retry_after_and_redact_token() {
    let (url, task) = server(429, json!({"ok":false,"error_code":429,"description":"retry 1:secret", "parameters":{"retry_after":3}})).await;
    let error = Bot::with_base_url("1:secret", url)
        .unwrap()
        .get_me()
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        Error::Telegram {
            code: 429,
            retry_after: Some(3),
            ..
        }
    ));
    assert!(!format!("{error:?}").contains("1:secret"));
    task.await.unwrap();
}
#[tokio::test]
async fn transport_errors_do_not_expose_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let error = Bot::with_base_url("1:secret", format!("http://{address}"))
        .unwrap()
        .get_me()
        .await
        .unwrap_err();
    assert!(!format!("{error:?} {error}").contains("1:secret"));
}
#[tokio::test]
async fn malformed_envelope_is_rejected() {
    let (url, task) = server(
        200,
        json!({"result":{"id":1,"is_bot":true,"first_name":"bot"}}),
    )
    .await;
    assert!(Bot::with_base_url("1:secret", url)
        .unwrap()
        .get_me()
        .await
        .is_err());
    task.await.unwrap();
}
#[test]
fn unknown_update_variants_and_inaccessible_callback_messages_are_accepted() {
    let update: Update =
        serde_json::from_value(json!({"update_id":1,"new_update_kind":{"anything":true}})).unwrap();
    assert!(update.message.is_none());
    let _: Update = serde_json::from_value(json!({"update_id":2,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":1,"is_bot":false,"first_name":"test"},"message":{"message_id":1,"date":0,"chat":{"id":1,"type":"private"}},"data":"x"}})).unwrap();
}

#[tokio::test]
async fn public_webhook_shortcut_sends_secret_and_preserves_pending_updates_by_default() {
    let (url, task) = server(200, json!({"ok":true,"result":true})).await;
    let bot = Bot::with_base_url("1:test", url).unwrap();
    assert!(bot
        .set_webhook("https://example.com/telegram", "my-secret")
        .await
        .unwrap());
    let request = task.await.unwrap();
    assert!(request.starts_with("POST /bot1:test/setWebhook "));
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"url":"https://example.com/telegram","secret_token":"my-secret","allowed_updates":["message","callback_query"]})
    );
    assert!(!format!(
        "{:?}",
        methods::SetWebhook::new("https://example.com/telegram".into()).secret_token("my-secret")
    )
    .contains("my-secret"));
}

#[tokio::test]
async fn full_webhook_request_preserves_local_server_fields() {
    let (url, task) = server(200, json!({ "ok": true, "result": true })).await;
    let bot = Bot::with_base_url("1:test", url).unwrap();
    let request = methods::SetWebhook::new("http://localhost:8080/hook".into())
        .secret_token("my-secret")
        .max_connections(10_000);
    assert!(bot.execute(request).await.unwrap());
    let request = task.await.unwrap();
    assert!(request.starts_with("POST /bot1:test/setWebhook "));
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"url":"http://localhost:8080/hook","secret_token":"my-secret","max_connections":10_000})
    );
}
#[tokio::test]
async fn webhook_info_and_explicit_deletion_are_typed() {
    let (url, task) = server(200, json!({"ok":true,"result":{"url":"https://example.com/telegram","has_custom_certificate":false,"pending_update_count":3,"last_error_message":"retry"}})).await;
    let info = Bot::with_base_url("1:test", url)
        .unwrap()
        .get_webhook_info()
        .await
        .unwrap();
    assert_eq!(info.pending_update_count, 3);
    assert_eq!(info.last_error_message.as_deref(), Some("retry"));
    task.await.unwrap();
    let (url, task) = server(200, json!({"ok":true,"result":true})).await;
    assert!(Bot::with_base_url("1:test", url)
        .unwrap()
        .delete_webhook(false)
        .await
        .unwrap());
    let request = task.await.unwrap();
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body, json!({"drop_pending_updates":false}));
}
#[tokio::test]
async fn public_webhook_shortcut_requires_https_and_a_valid_secret() {
    let bot = Bot::with_base_url("1:test", "http://127.0.0.1:1").unwrap();
    for (url, secret, field) in [
        ("http://example.com/telegram", "secret", "HTTPS"),
        ("https://example.com/telegram", "bad secret", "secret"),
        ("https://example.com/telegram", "", "secret"),
    ] {
        assert!(matches!(
            bot.set_webhook(url, secret).await,
            Err(Error::Configuration(reason)) if reason.contains(field)
        ));
    }
}
#[tokio::test]
async fn raw_json_requests_distinguish_null_result_from_missing_result() {
    let (url, task) = server(200, json!({"ok":true,"result":null})).await;
    let result: Value = Bot::with_base_url("1:test", url)
        .unwrap()
        .request("testNull", &json!({}))
        .await
        .unwrap();
    assert_eq!(result, Value::Null);
    task.await.unwrap();
}

#[tokio::test]
async fn java_style_shortcuts_send_correct_telegram_requests() {
    let (url, task) = server(200, json!({"ok":true,"result":{"message_id":12}})).await;
    let bot = Bot::with_base_url("1:test", url).unwrap();
    let id = bot.copy_message(5, 8, 10).await.unwrap();
    assert_eq!(id, 12);
    let raw = task.await.unwrap();
    assert!(raw.starts_with("POST /bot1:test/copyMessage "));
    let body: Value = serde_json::from_str(raw.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(body, json!({"chat_id":5,"from_chat_id":8,"message_id":10}));

    let (url, task) = server(200, json!({"ok":true,"result":{"message_id":9,"date":1,"chat":{"id":5,"type":"private"},"photo":[{"file_id":"abc","file_unique_id":"unique-abc","width":1,"height":1}]}})).await;
    let message = Bot::with_base_url("1:test", url)
        .unwrap()
        .send_photo_by_id(5, "abc")
        .await
        .unwrap();
    assert_eq!(message.primary_file_id(), Some("abc"));
    let raw = task.await.unwrap();
    assert!(raw.starts_with("POST /bot1:test/sendPhoto "));
}
