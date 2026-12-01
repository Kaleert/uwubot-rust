#![cfg(feature = "webhook")]
use nyagram::{prelude::*, webhook::WebhookConfig};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::{
    net::TcpListener,
    sync::{oneshot, Notify},
    time::{timeout, Duration},
};

fn config() -> WebhookConfig {
    WebhookConfig::new("/telegram", "test-secret").unwrap()
}
fn app() -> Nyagram {
    Nyagram::new(Bot::new("1:test").unwrap()).bot_username("TestBot")
}
fn update(id: i64, command: &str) -> Value {
    json!({"update_id":id,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"Test"},"text":command}})
}
async fn serve(router: axum::Router) -> (String, oneshot::Sender<()>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/telegram", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
            .unwrap();
    });
    (url, stop, task)
}
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .unwrap()
}
async fn post(url: &str, update: &Value) -> u16 {
    client()
        .post(url)
        .header("x-telegram-bot-api-secret-token", "test-secret")
        .json(update)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}
#[tokio::test]
async fn authenticates_before_parsing_and_enforces_method_body_and_json_limits() {
    let router = app().webhook_router(config().max_body_bytes(256)).unwrap();
    let (url, stop, task) = serve(router).await;
    assert_eq!(
        client()
            .post(&url)
            .body("not json")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client()
            .post(&url)
            .header("x-telegram-bot-api-secret-token", "wrong")
            .body("x".repeat(1000))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client()
            .post(&url)
            .header("x-telegram-bot-api-secret-token", "test-secret")
            .body("not json")
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    assert_eq!(
        client()
            .post(&url)
            .header("x-telegram-bot-api-secret-token", "test-secret")
            .body("x".repeat(1000))
            .send()
            .await
            .unwrap()
            .status(),
        413
    );
    assert_eq!(client().get(&url).send().await.unwrap().status(), 405);
    assert_eq!(post(&url, &json!({"update_id":1})).await, 200);
    stop.send(()).unwrap();
    task.await.unwrap();
}
#[tokio::test]
async fn successful_updates_are_deduplicated_and_cache_is_bounded() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let router = app()
        .handler(Handler::command("/ok", move |_| {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }))
        .webhook_router(config().deduplication(1, Duration::from_secs(60)))
        .unwrap();
    let (url, stop, task) = serve(router).await;
    for id in [1, 1, 2, 1] {
        assert_eq!(post(&url, &update(id, "/ok@TestBot")).await, 200);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    stop.send(()).unwrap();
    task.await.unwrap();
}
#[tokio::test]
async fn internal_errors_and_panics_return_500_and_are_retryable() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let router = app()
        .handler(Handler::command("/fail", move |_| {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                Err(Error::MissingState("internal detail"))
            }
        }))
        .handler(Handler::command("/panic", |_| async {
            panic!("test panic");
        }))
        .webhook_router(config())
        .unwrap();
    let (url, stop, task) = serve(router).await;
    for _ in 0..2 {
        assert_eq!(post(&url, &update(1, "/fail")).await, 500);
    }
    for _ in 0..2 {
        assert_eq!(post(&url, &update(2, "/panic")).await, 500);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    stop.send(()).unwrap();
    task.await.unwrap();
}
#[tokio::test]
async fn concurrency_is_bounded_in_flight_duplicates_retry_and_shutdown_drains() {
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let (s, r) = (started.clone(), release.clone());
    let router = app()
        .concurrency(1)
        .handler(Handler::command("/slow", move |_| {
            let (s, r) = (s.clone(), r.clone());
            async move {
                s.notify_one();
                r.notified().await;
                Ok(())
            }
        }))
        .webhook_router(config())
        .unwrap();
    let (url, stop, task) = serve(router).await;
    let first_url = url.clone();
    let first = tokio::spawn(async move { post(&first_url, &update(1, "/slow")).await });
    timeout(Duration::from_secs(3), started.notified())
        .await
        .unwrap();
    assert_eq!(post(&url, &update(1, "/slow")).await, 503);
    assert_eq!(post(&url, &update(2, "/slow")).await, 503);
    stop.send(()).unwrap();
    assert!(!task.is_finished());
    release.notify_one();
    assert_eq!(first.await.unwrap(), 200);
    timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap();
}
struct SilentErrors;
impl ErrorHandler for SilentErrors {
    fn handle(&self, _: Context, _: &Error) -> nyagram::BoxFuture<Result<()>> {
        Box::pin(async { Ok(()) })
    }
}
#[tokio::test]
async fn user_errors_are_acknowledged_without_telegram_retries() {
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let router = app()
        .error_handler(SilentErrors)
        .handler(Handler::command("/bad", move |_| {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                Err(Error::Argument("invalid".into()))
            }
        }))
        .webhook_router(config())
        .unwrap();
    let (url, stop, task) = serve(router).await;
    for _ in 0..2 {
        assert_eq!(post(&url, &update(1, "/bad")).await, 200);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    stop.send(()).unwrap();
    task.await.unwrap();
}
#[test]
fn config_rejects_invalid_secrets_and_dynamic_routes_without_panicking() {
    for path in ["relative", "/{dynamic}", "/wild/*", "/query?a=b"] {
        assert!(WebhookConfig::new(path, "secret").is_err());
    }
    for secret in ["", "with spaces", "кириллица"] {
        assert!(WebhookConfig::new("/telegram", secret).is_err());
    }
    assert!(!format!("{:?}", config()).contains("test-secret"));
    assert!(app().webhook_router(config().max_body_bytes(0)).is_err());
}

#[tokio::test]
async fn application_webhook_lifecycle_accepts_updates_and_stops_cleanly() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/telegram", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(app().check_updates(false).run_webhook_until(
        listener,
        config(),
        async {
            let _ = stopped.await;
        },
    ));
    assert_eq!(post(&url, &json!({"update_id":123})).await, 200);
    stop.send(()).unwrap();
    timeout(Duration::from_secs(3), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[test]
fn oversized_concurrency_is_a_configuration_error_not_a_router_panic() {
    assert!(app()
        .concurrency(usize::MAX)
        .webhook_router(config())
        .is_err());
}
