#![cfg(feature = "polling")]
use nyagram::prelude::*;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::{timeout, Duration},
};
async fn read_request(socket: &mut TcpStream) -> Value {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        let n = socket.read(&mut chunk).await.unwrap();
        assert!(n > 0);
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&bytes[..end]);
            let len: usize = header
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse().unwrap())
                })
                .unwrap();
            if bytes.len() >= end + 4 + len {
                return serde_json::from_slice(&bytes[end + 4..end + 4 + len]).unwrap();
            }
        }
    }
}
async fn respond(socket: &mut TcpStream, body: Value) {
    let body = body.to_string();
    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
}
#[tokio::test]
async fn polling_tracks_offset_bounds_concurrency_orders_sessions_and_drains() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = read_request(&mut socket).await;
        assert!(request.get("offset").is_none());
        assert_eq!(
            request["allowed_updates"],
            json!(["message", "callback_query"])
        );
        let updates: Vec<_> = (1..=4).map(|id| json!({"update_id":id,"message":{"message_id":id,"date":1,"chat":{"id": if id == 3 { 1 } else { id },"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"Test"},"text":"/work"}})).collect();
        respond(&mut socket, json!({"ok":true,"result":updates})).await;
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = read_request(&mut socket).await;
        assert_eq!(request["offset"], 5);
        stop.send(()).unwrap();
    });
    let running = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let finished = Arc::new(Mutex::new(Vec::new()));
    let (r, p, f) = (running.clone(), peak.clone(), finished.clone());
    let app = Nyagram::new(bot)
        .check_updates(false)
        .bot_username("testbot")
        .concurrency(2)
        .concurrency_scope(nyagram::ConcurrencyScope::UserInChat)
        .handler(Handler::command("/work", move |ctx| {
            let (r, p, f) = (r.clone(), p.clone(), f.clone());
            async move {
                let active = r.fetch_add(1, Ordering::SeqCst) + 1;
                p.fetch_max(active, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(20)).await;
                f.lock().unwrap().push(ctx.update.update_id);
                r.fetch_sub(1, Ordering::SeqCst);
                Ok(())
            }
        }));
    timeout(
        Duration::from_secs(5),
        app.run_until(async {
            stopped.await.unwrap();
        }),
    )
    .await
    .unwrap()
    .unwrap();
    server.await.unwrap();
    let finished = finished.lock().unwrap();
    assert_eq!(finished.len(), 4);
    assert!(
        finished.iter().position(|n| *n == 1).unwrap()
            < finished.iter().position(|n| *n == 3).unwrap()
    );
    assert_eq!(running.load(Ordering::SeqCst), 0);
    assert_eq!(peak.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn polling_conflict_is_fatal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await;
        respond(
            &mut socket,
            json!({"ok":false,"error_code":409,"description":"webhook active"}),
        )
        .await;
    });
    let result = timeout(
        Duration::from_secs(5),
        Nyagram::new(bot)
            .check_updates(false)
            .bot_username("testbot")
            .run_until(std::future::pending()),
    )
    .await
    .unwrap();
    assert!(matches!(
        result,
        Err(Error::Api(nyagram::api::Error::Telegram { code: 409, .. }))
    ));
    server.await.unwrap();
}
#[tokio::test]
async fn polling_conflict_without_telegram_json_is_fatal() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        read_request(&mut socket).await;
        socket
            .write_all(
                b"HTTP/1.1 409 Conflict\r\nContent-Length: 8\r\nConnection: close\r\n\r\nconflict",
            )
            .await
            .unwrap();
    });

    let result = timeout(
        Duration::from_secs(3),
        Nyagram::new(Bot::with_base_url("1:test", url).unwrap())
            .check_updates(false)
            .bot_username("testbot")
            .run_until(std::future::pending()),
    )
    .await
    .expect("polling must exit on a conflict");
    assert!(matches!(
        result,
        Err(Error::Api(nyagram::api::Error::Http(409)))
    ));
    server.await.unwrap();
}

#[tokio::test]
async fn polling_config_and_repository_resume_and_persist_the_accepted_offset() {
    use nyagram::{
        core::polling::PollingConfig,
        repository::{BotStateRepository, InMemoryBotStateRepository},
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = read_request(&mut socket).await;
        assert_eq!(request["offset"], 11);
        assert_eq!(request["timeout"], 7);
        assert_eq!(request["limit"], 2);
        respond(&mut socket,json!({"ok":true,"result":[{"update_id":11,"message":{"message_id":11,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"A"},"text":"/ack"}}]})).await;
        let (mut socket, _) = listener.accept().await.unwrap();
        assert_eq!(read_request(&mut socket).await["offset"], 12);
        stop.send(()).unwrap();
    });
    let repository = InMemoryBotStateRepository::default();
    repository.save(10).await.unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let counter = count.clone();
    let app = Nyagram::new(Bot::with_base_url("1:test", url).unwrap())
        .check_updates(false)
        .bot_username("testbot")
        .polling_options(PollingConfig {
            timeout_seconds: 7,
            batch_limit: 2,
            ..Default::default()
        })
        .state_repository(repository.clone())
        .handler(Handler::command("/ack", move |_| {
            let counter = counter.clone();
            async move {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }));
    timeout(
        Duration::from_secs(5),
        app.run_until(async { stopped.await.unwrap() }),
    )
    .await
    .unwrap()
    .unwrap();
    server.await.unwrap();
    assert_eq!(repository.load().await.unwrap(), Some(11));
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert!(Nyagram::new(Bot::new("1:test").unwrap())
        .polling_options(PollingConfig {
            batch_limit: 0,
            ..Default::default()
        })
        .build()
        .is_err());
}
