#![cfg(feature = "macros")]
#[path = "../examples/controller/mod.rs"]
mod app;
use nyagram::prelude::*;
use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::{timeout, Duration},
};

async fn read_request(socket: &mut TcpStream) -> (String, Value) {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let n = socket.read(&mut chunk).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&bytes[..end]);
            let length: usize = header
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse().unwrap())
                })
                .unwrap();
            if bytes.len() >= end + 4 + length {
                return (
                    header
                        .lines()
                        .next()
                        .unwrap()
                        .split_whitespace()
                        .nth(1)
                        .unwrap()
                        .to_owned(),
                    serde_json::from_slice(&bytes[end + 4..end + 4 + length]).unwrap(),
                );
            }
        }
    }
}
async fn mock() -> (
    Bot,
    oneshot::Sender<()>,
    tokio::task::JoinHandle<Vec<(String, Value)>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let (stop, mut stopped) = oneshot::channel();
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        loop {
            let (mut socket, _) = tokio::select! { _ = &mut stopped => break, result = listener.accept() => result.unwrap() };
            let (path, request) = read_request(&mut socket).await;
            let result = if path.ends_with("/answerCallbackQuery") {
                json!(true)
            } else {
                assert!(path.ends_with("/sendMessage") || path.ends_with("/editMessageText"));
                json!({"message_id":100,"date":1,"chat":{"id":99,"type":"private"}})
            };
            let body = json!({"ok":true,"result":result}).to_string();
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            requests.push((path, request));
        }
        requests
    });
    (bot, stop, task)
}
fn message(user: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":99,"type":"private"},"from":{"id":user,"is_bot":false,"first_name":"Test"},"text":text}})).unwrap()
}
async fn send(dispatcher: &nyagram::Dispatcher, user: i64, text: &str) -> Result<bool> {
    timeout(
        Duration::from_secs(3),
        dispatcher.dispatch_with_feedback(message(user, text)),
    )
    .await
    .unwrap()
}
#[tokio::test]
async fn actual_demo_bot_help_access_limits_buttons_and_extractors_work_together() {
    let (bot, stop, requests) = mock().await;
    let dispatcher = app::application(bot, Some(7)).build().unwrap();
    for text in [
        "/start",
        "/greet \"Вася Пупкин\" -l",
        "/whoami",
        "/help",
        "/admin",
        "/level",
        "/hidden",
        "/badbutton",
    ] {
        assert!(send(&dispatcher, 7, text).await.unwrap());
    }
    assert!(matches!(
        send(&dispatcher, 7, "/denied").await,
        Err(Error::PermissionDenied(_))
    ));
    assert!(send(&dispatcher, 8, "/help").await.unwrap());
    assert!(matches!(
        send(&dispatcher, 8, "/admin").await,
        Err(Error::PermissionDenied(_))
    ));
    assert!(matches!(
        send(&dispatcher, 8, "/level").await,
        Err(Error::LevelDenied)
    ));
    for _ in 0..2 {
        assert!(send(&dispatcher, 7, "/limited").await.unwrap());
    }
    assert!(matches!(
        send(&dispatcher, 7, "/limited").await,
        Err(Error::RateLimited)
    ));
    let callback = serde_json::from_value(json!({"update_id":2,"callback_query":{"chat_instance":"test-chat","id":"broken-q","from":{"id":7,"is_bot":false,"first_name":"Test"},"data":"broken:not-a-number"}})).unwrap();
    assert!(matches!(
        timeout(
            Duration::from_secs(3),
            dispatcher.dispatch_with_feedback(callback)
        )
        .await
        .unwrap(),
        Err(Error::Argument(_))
    ));
    stop.send(()).unwrap();
    let requests = requests.await.unwrap();
    assert_eq!(
        requests[0].1["reply_markup"]["inline_keyboard"][0][0]["callback_data"],
        "profile:open:7"
    );
    assert_eq!(requests[1].1["text"], "ПРИВЕТ, ВАСЯ ПУПКИН!");
    assert_eq!(requests[2].1["text"], "ID: 7\nУровень: 10");
    let helps: Vec<_> = requests
        .iter()
        .filter_map(|(_, body)| {
            body["text"]
                .as_str()
                .filter(|t| t.starts_with("Доступные команды:"))
        })
        .collect();
    assert_eq!(helps.len(), 2);
    assert!(helps[0].contains("/admin"));
    assert!(helps[0].contains("/level"));
    assert!(!helps[1].contains("/admin"));
    assert!(!helps[1].contains("/level"));
    assert!(helps
        .iter()
        .all(|text| !text.contains("/hidden") && !text.contains("/denied")));
    assert_eq!(requests.last().unwrap().1["callback_query_id"], "broken-q");
}
#[cfg(feature = "fsm")]
#[tokio::test]
async fn actual_demo_bot_registration_validation_completion_and_cancel_work_together() {
    let (bot, stop, requests) = mock().await;
    let dispatcher = app::application(bot, None).build().unwrap();
    for text in [
        "/register",
        "Alice",
        "not-an-age",
        "25",
        "/status",
        "/cancel",
        "/status",
    ] {
        assert!(send(&dispatcher, 7, text).await.unwrap());
    }
    stop.send(()).unwrap();
    let requests = requests.await.unwrap();
    let text = |index: usize| requests[index].1["text"].as_str().unwrap();
    assert!(text(0).contains("Как тебя зовут"));
    assert!(text(1).contains("Сколько тебе лет"));
    assert!(text(2).contains("от 1 до 120"));
    assert!(text(3).contains("Регистрация завершена"));
    assert!(text(4).contains("Completed") && text(4).contains("Alice") && text(4).contains("25"));
    assert!(text(6).contains("Состояние: None") && !text(6).contains("Alice"));
}
