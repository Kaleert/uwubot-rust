#![cfg(all(
    feature = "webhook",
    feature = "full-api",
    feature = "multipart",
    feature = "files"
))]
use axum::{
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, State},
    http::{Request, Response, StatusCode},
    Router,
};
use nyagram::{
    api::{
        Bot, ChatId, InputFile,
        {methods::*, objects::*},
    },
    feature::{
        broadcast::BroadcastManager,
        files::FileService,
        forum::{InMemoryTopicIdCache, TopicService},
    },
};
use serde_json::json;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::sync::oneshot;
struct Server {
    url: String,
    stop: Option<oneshot::Sender<()>>,
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}
async fn server<F, Fut>(handle: F) -> Server
where
    F: Fn(Request<Body>) -> Fut + Clone + Send + Sync + 'static,
    Fut: std::future::Future<Output = Response<Body>> + Send + 'static,
{
    async fn handler<F, Fut>(State(handle): State<F>, request: Request<Body>) -> Response<Body>
    where
        F: Fn(Request<Body>) -> Fut + Clone + Send + Sync + 'static,
        Fut: std::future::Future<Output = Response<Body>> + Send,
    {
        handle(request).await
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = oneshot::channel();
    let app = Router::new()
        .fallback(handler::<F, Fut>)
        .layer(DefaultBodyLimit::disable())
        .with_state(handle);
    tokio::spawn(async {
        axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = stopped.await;
            })
            .await
            .unwrap();
    });
    Server {
        url,
        stop: Some(stop),
    }
}
fn response(value: serde_json::Value) -> Response<Body> {
    Response::new(Body::from(value.to_string()))
}
#[tokio::test]
async fn multipart_streams_paths_and_deduplicates_nested_files() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = captured.clone();
    let mock = server(move |request| {
        let sink = sink.clone();
        async move {
            assert!(request.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with("multipart/form-data; boundary="));
            assert_eq!(request.uri().path(), "/bot1:test/sendMediaGroup");
            let bytes = axum::body::to_bytes(request.into_body(), 4 * 1024 * 1024)
                .await
                .unwrap();
            *sink.lock().unwrap() = bytes.to_vec();
            response(json!({"ok":true,"result":[]}))
        }
    })
    .await;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("disk.bin");
    let payload = vec![b'x'; 1024 * 1024];
    tokio::fs::write(&path, &payload).await.unwrap();
    let file = InputFile::path(&path).unwrap();
    let media = |file: InputFile| {
        let mut photo: InputMediaPhoto =
            serde_json::from_value(json!({"type":"photo","media":"placeholder"})).unwrap();
        photo.media = file;
        photo
    };
    let request = SendMediaGroup::new(
        ChatId::Id(5),
        vec![media(file.clone()).into(), media(file).into()],
    );
    Bot::with_base_url("1:test", &mock.url)
        .unwrap()
        .execute(request)
        .await
        .unwrap();
    let bytes = captured.lock().unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(text.matches("filename=\"disk.bin\"").count(), 1);
    assert_eq!(text.matches("attach://nyagram_").count(), 2);
    assert!(bytes.windows(payload.len()).any(|w| w == payload));
}
#[tokio::test]
async fn downloads_are_atomic_bounded_and_validate_paths() {
    let mock=server(|request|async move{match request.uri().path(){"/bot1:test/getFile"=>response(json!({"ok":true,"result":{"file_id":"id","file_unique_id":"unique","file_path":"data/file.bin"}})),"/file/bot1:test/data/file.bin"=>Response::new(Body::from("payload")),"/file/bot1:test/large"=>{let chunks=futures_util::stream::iter([Ok::<_,std::io::Error>(Bytes::from_static(b"1234")),Ok(Bytes::from_static(b"5678"))]);Response::new(Body::from_stream(chunks))},_=>Response::builder().status(StatusCode::NOT_FOUND).body(Body::empty()).unwrap()}}).await;
    let bot = Bot::with_base_url("1:test", &mock.url).unwrap();
    let service = FileService::new(bot.clone(), 7).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dest = temp.path().join("result");
    service.download("id", &dest).await.unwrap();
    assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"payload");
    assert!(service.download_path("large", &dest).await.is_err());
    assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"payload");
    assert!(service.download_path("../secret", &dest).await.is_err());
    assert!(service.download_path("/absolute", &dest).await.is_err());
    assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
}
#[tokio::test]
async fn topic_creation_is_coalesced_and_delete_invalidates_cache() {
    let created = Arc::new(AtomicUsize::new(0));
    let counter = created.clone();
    let mock=server(move|request|{let counter=counter.clone();async move{if request.uri().path().ends_with("createForumTopic"){let id=counter.fetch_add(1,Ordering::SeqCst)+1;tokio::time::sleep(Duration::from_millis(5)).await;response(json!({"ok":true,"result":{"message_thread_id":id,"name":"topic","icon_color":0}}))}else{response(json!({"ok":true,"result":true}))}}}).await;
    let service = TopicService::new(
        Bot::with_base_url("1:test", &mock.url).unwrap(),
        InMemoryTopicIdCache::default(),
    );
    let (a, b) = tokio::join!(
        service.get_or_create(1, "topic"),
        service.get_or_create(1, "topic")
    );
    assert_eq!(a.unwrap(), 1);
    assert_eq!(b.unwrap(), 1);
    assert_eq!(created.load(Ordering::SeqCst), 1);
    service.delete(1, 1).await.unwrap();
    assert_eq!(service.get_or_create(1, "topic").await.unwrap(), 2);
}
#[tokio::test]
async fn broadcast_bounds_inflight_requests_counts_errors_and_consumes_lazily() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (a, p) = (active.clone(), peak.clone());
    let mock=server(move|request|{let (a,p)=(a.clone(),p.clone());async move{let bytes=axum::body::to_bytes(request.into_body(),4096).await.unwrap();let value:serde_json::Value=serde_json::from_slice(&bytes).unwrap();let id=value["chat_id"].as_i64().unwrap();let count=a.fetch_add(1,Ordering::SeqCst)+1;p.fetch_max(count,Ordering::SeqCst);tokio::time::sleep(Duration::from_millis(20)).await;a.fetch_sub(1,Ordering::SeqCst);if id==3{response(json!({"ok":false,"error_code":403,"description":"blocked"}))}else{response(json!({"ok":true,"result":{"message_id":id,"date":1,"chat":{"id":id,"type":"private"}}}))}}}).await;
    let consumed = AtomicUsize::new(0);
    let targets = (1..=10).inspect(|_| {
        consumed.fetch_add(1, Ordering::SeqCst);
    });
    let manager =
        BroadcastManager::new(Bot::with_base_url("1:test", &mock.url).unwrap(), 3, 10000).unwrap();
    let report = manager
        .text(targets, "test", std::future::pending())
        .await
        .unwrap();
    assert_eq!(report.attempted, 10);
    assert_eq!(report.delivered, 9);
    assert_eq!(report.failed, 1);
    assert_eq!(report.blocked, 1);
    assert_eq!(
        report.attempted,
        report.delivered + report.failed + report.cancelled
    );
    assert!((2..=3).contains(&peak.load(Ordering::SeqCst)));
    assert_eq!(consumed.load(Ordering::SeqCst), 10);
    let consumed = AtomicUsize::new(0);
    let report = manager
        .text(
            (1..).inspect(|_| {
                consumed.fetch_add(1, Ordering::SeqCst);
            }),
            "stop",
            async {},
        )
        .await
        .unwrap();
    assert!(report.stopped);
    assert_eq!(report.attempted, 0);
    assert_eq!(consumed.load(Ordering::SeqCst), 0);
}
#[tokio::test]
async fn broadcast_cancellation_interrupts_retry_wait() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = attempts.clone();
    let mock=server(move |_|{counter.fetch_add(1,Ordering::SeqCst);async{response(json!({"ok":false,"error_code":429,"description":"slow","parameters":{"retry_after":100}}))}}).await;
    let manager =
        BroadcastManager::new(Bot::with_base_url("1:test", &mock.url).unwrap(), 1, 10000).unwrap();
    let report = tokio::time::timeout(
        Duration::from_secs(2),
        manager.text(1.., "retry", async {
            tokio::time::sleep(Duration::from_millis(100)).await
        }),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(report.stopped);
    assert_eq!(report.cancelled, 1);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}
struct PerRequestClient {
    calls: Arc<AtomicUsize>,
    failures: Arc<AtomicUsize>,
}
impl nyagram::client::proxy::ClientProvider for PerRequestClient {
    fn select(&self, default: &reqwest::Client) -> nyagram::client::proxy::SelectedClient {
        self.calls.fetch_add(1, Ordering::SeqCst);
        nyagram::client::proxy::SelectedClient::new("test", default.clone())
    }
    fn on_error(
        &self,
        selected: &nyagram::client::proxy::SelectedClient,
        error: &nyagram::api::Error,
    ) {
        assert_eq!(&*selected.label, "test");
        assert!(!error.to_string().contains("1:test"));
        self.failures.fetch_add(1, Ordering::SeqCst);
    }
}
#[tokio::test]
async fn client_provider_runs_before_every_request_and_gets_transport_errors() {
    let mock = server(|_| async {
        response(json!({"ok":true,"result":{"id":1,"is_bot":true,"first_name":"Bot"}}))
    })
    .await;
    let calls = Arc::new(AtomicUsize::new(0));
    let failures = Arc::new(AtomicUsize::new(0));
    let bot = Bot::with_base_url("1:test", &mock.url)
        .unwrap()
        .client_provider(PerRequestClient {
            calls: calls.clone(),
            failures: failures.clone(),
        });
    bot.get_me().await.unwrap();
    bot.get_me().await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(failures.load(Ordering::SeqCst), 0);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let bot = Bot::with_base_url("1:test", url)
        .unwrap()
        .client_provider(PerRequestClient {
            calls,
            failures: failures.clone(),
        });
    assert!(bot.get_me().await.is_err());
    assert_eq!(failures.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn client_provider_observes_truncated_response_bodies() {
    use futures_util::{stream, StreamExt};
    use nyagram::api::Error as ApiError;

    let mock = server(|request| async {
        let path = request.uri().path().to_owned();
        if path.ends_with("/getWebhookInfo") {
            return response(json!({"ok":false,"error_code":400,"description":"invalid request"}));
        }
        axum::body::to_bytes(request.into_body(), 4096)
            .await
            .unwrap();
        let chunks =
            stream::iter([Ok(Bytes::from_static(b"partial"))]).chain(stream::once(async {
                tokio::time::sleep(Duration::from_millis(20)).await;
                Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "mock response stopped",
                ))
            }));
        Response::new(Body::from_stream(chunks))
    })
    .await;

    let calls = Arc::new(AtomicUsize::new(0));
    let failures = Arc::new(AtomicUsize::new(0));
    let bot = Bot::with_base_url("1:test", &mock.url)
        .unwrap()
        .client_provider(PerRequestClient {
            calls: calls.clone(),
            failures: failures.clone(),
        });
    assert!(matches!(bot.get_me().await, Err(ApiError::Transport(error)) if error.is_decode()));
    assert_eq!(failures.load(Ordering::SeqCst), 1);

    let upload = InputFile::bytes("photo.jpg", Bytes::from_static(b"image")).unwrap();
    let send = SendPhoto::new(upload).chat_id(42);
    assert!(
        matches!(bot.execute(send).await, Err(ApiError::Transport(error)) if error.is_decode())
    );
    assert_eq!(failures.load(Ordering::SeqCst), 2);

    let directory = tempfile::tempdir().unwrap();
    let destination = directory.path().join("download.bin");
    tokio::fs::write(&destination, b"old file").await.unwrap();
    let files = FileService::new(bot.clone(), 1024).unwrap();
    assert!(matches!(
        files.download_path("download.bin", &destination).await,
        Err(nyagram::Error::Api(ApiError::Transport(error))) if error.is_decode()
    ));
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"old file");
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    assert_eq!(failures.load(Ordering::SeqCst), 3);

    assert!(matches!(
        bot.get_webhook_info().await,
        Err(ApiError::Telegram { code: 400, .. })
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 4);
    assert_eq!(failures.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn multibot_webhook_router_keeps_secrets_and_handlers_separate() {
    use nyagram::{bot::MultiBot, prelude::*, webhook::WebhookConfig};
    let count = Arc::new(AtomicUsize::new(0));
    let mut bots = MultiBot::new();
    for (id, increment) in [("one", 1), ("two", 10)] {
        let count = count.clone();
        let app = Nyagram::new(Bot::new("1:test").unwrap())
            .bot_username(id)
            .handler(Handler::command("/start", move |_| {
                let count = count.clone();
                async move {
                    count.fetch_add(increment, Ordering::SeqCst);
                    Ok(())
                }
            }));
        bots = bots.bot(id, app).unwrap();
    }
    let router = bots
        .webhook_router(|id| WebhookConfig::new(format!("/bot/{id}"), format!("secret-{id}")))
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = reqwest::Client::new();
    let payload = json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"A"},"text":"/start"}});
    for (id, secret, status) in [
        ("one", "secret-one", 200),
        ("two", "secret-one", 401),
        ("two", "secret-two", 200),
    ] {
        assert_eq!(
            client
                .post(format!("http://{address}/bot/{id}"))
                .header("X-Telegram-Bot-Api-Secret-Token", secret)
                .json(&payload)
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
            status
        );
    }
    assert_eq!(count.load(Ordering::SeqCst), 11);
    task.abort();
}

#[tokio::test]
async fn broadcast_shutdown_still_cancels_after_all_recipients_were_scheduled() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = attempts.clone();
    let mock=server(move|_| {counter.fetch_add(1,Ordering::SeqCst);async{response(json!({"ok":false,"error_code":429,"description":"slow","parameters":{"retry_after":100}}))}}).await;
    let manager =
        BroadcastManager::new(Bot::with_base_url("1:test", &mock.url).unwrap(), 4, 10000).unwrap();
    let report = tokio::time::timeout(
        Duration::from_secs(2),
        manager.text([1], "retry", async {
            tokio::time::sleep(Duration::from_millis(100)).await
        }),
    )
    .await
    .expect("shutdown must reach tasks during the final drain")
    .unwrap();
    assert!(report.stopped);
    assert_eq!(report.attempted, 1);
    assert_eq!(report.cancelled, 1);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn downloading_creates_nested_directories_and_empty_responses_preserve_existing_files() {
    let mock = server(|request| async move {
        if request.uri().path().ends_with("/empty") {
            Response::new(Body::empty())
        } else {
            Response::new(Body::from("data"))
        }
    })
    .await;
    let service = FileService::new(Bot::with_base_url("1:test", &mock.url).unwrap(), 100).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let destination = tmp.path().join("nested/deeper/file");
    service
        .download_path("payload", &destination)
        .await
        .unwrap();
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"data");
    assert!(service.download_path("empty", &destination).await.is_err());
    assert_eq!(tokio::fs::read(&destination).await.unwrap(), b"data");
    assert_eq!(
        std::fs::read_dir(destination.parent().unwrap())
            .unwrap()
            .count(),
        1
    );
    let absent = destination.with_file_name("absent");
    assert!(service.download_path("empty", &absent).await.is_err());
    assert!(!absent.exists());
}

#[tokio::test]
async fn updating_a_full_topic_cache_does_not_evict_another_topic() {
    use nyagram::feature::forum::TopicIdCache;
    let cache = InMemoryTopicIdCache::default();
    for id in 0..4096 {
        cache.set(1, id.to_string(), id).await.unwrap();
    }
    for id in 0..4096 {
        cache.set(1, id.to_string(), id + 4096).await.unwrap();
    }
    for id in 0..4096 {
        assert_eq!(cache.get(1, id.to_string()).await.unwrap(), Some(id + 4096));
    }
}

#[tokio::test]
async fn topic_creation_in_different_chats_does_not_block_on_another_chat() {
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let mock=server(move |request| {let barrier=barrier.clone();async move {
        let bytes=axum::body::to_bytes(request.into_body(),4096).await.unwrap();
        let body:serde_json::Value=serde_json::from_slice(&bytes).unwrap();
        barrier.wait().await;
        response(json!({"ok":true,"result":{"message_thread_id":body["chat_id"],"name":"topic","icon_color":0}}))
    }}).await;
    let service = TopicService::new(
        Bot::with_base_url("1:test", &mock.url).unwrap(),
        InMemoryTopicIdCache::default(),
    );
    let (a, b) = tokio::time::timeout(Duration::from_secs(2), async {
        tokio::join!(
            service.get_or_create(1, "topic"),
            service.get_or_create(2, "topic")
        )
    })
    .await
    .expect("different chats should create topics concurrently");
    assert_eq!(a.unwrap(), 1);
    assert_eq!(b.unwrap(), 2);
}

#[tokio::test]
async fn false_topic_results_do_not_mutate_the_topic_cache() {
    use nyagram::{api::Error as ApiError, feature::forum::TopicIdCache};
    let mock = server(|_| async { response(json!({"ok":true,"result":false})) }).await;
    let bot = Bot::with_base_url("1:test", &mock.url).unwrap();
    // The low-level typed API preserves a legitimate boolean result for its caller.
    assert!(!bot
        .execute(CloseForumTopic::new(1.into(), 7))
        .await
        .unwrap());
    let cache = InMemoryTopicIdCache::default();
    cache.set(1, "old".into(), 7).await.unwrap();
    let service = TopicService::new(bot, cache.clone());
    for result in [
        service.close(1, 7).await,
        service.reopen(1, 7).await,
        service.unpin_all(1, 7).await,
        service.edit(1, 7, Some("new".into()), None).await,
        service.delete(1, 7).await,
    ] {
        assert!(matches!(
            result,
            Err(nyagram::Error::Api(ApiError::UnexpectedResult(_)))
        ));
    }
    assert_eq!(cache.get(1, "old".into()).await.unwrap(), Some(7));
    assert_eq!(cache.get(1, "new".into()).await.unwrap(), None);
}

#[tokio::test]
async fn editing_only_the_icon_keeps_the_cached_name() {
    use nyagram::feature::forum::TopicIdCache;
    let mock = server(|request| async {
        assert!(request.uri().path().ends_with("/editForumTopic"));
        let body = axum::body::to_bytes(request.into_body(), 4096)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body,
            json!({"chat_id":1,"message_thread_id":7,"name":"","icon_custom_emoji_id":""})
        );
        response(json!({"ok":true,"result":true}))
    })
    .await;
    let cache = InMemoryTopicIdCache::default();
    cache.set(1, "original".into(), 7).await.unwrap();
    let service = TopicService::new(
        Bot::with_base_url("1:test", &mock.url).unwrap(),
        cache.clone(),
    );
    service
        .edit(1, 7, Some(String::new()), Some(String::new()))
        .await
        .unwrap();
    assert_eq!(cache.get(1, "original".into()).await.unwrap(), Some(7));
    assert_eq!(cache.get(1, String::new()).await.unwrap(), None);
}

#[tokio::test]
async fn payment_decisions_serialize_approval_rejection_and_shipping() {
    use nyagram::feature::payments::PaymentService;
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = captured.clone();
    let mock = server(move |request| {
        let sink = sink.clone();
        async move {
            let path = request.uri().path().to_string();
            let bytes = axum::body::to_bytes(request.into_body(), 4096)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            sink.lock().unwrap().push((path, body));
            response(json!({"ok":true,"result":true}))
        }
    })
    .await;
    let service = PaymentService::new(Bot::with_base_url("1:test", &mock.url).unwrap());
    assert!(service.approve_pre_checkout("a").await.unwrap());
    assert!(service
        .reject_pre_checkout("b", "out of stock")
        .await
        .unwrap());
    assert!(service
        .answer_shipping(
            "c",
            vec![ShippingOption::new(
                "courier".into(),
                "Courier".into(),
                vec![LabeledPrice::new("Delivery".into(), 100)]
            )]
        )
        .await
        .unwrap());
    assert!(service.reject_shipping("d", "not available").await.unwrap());
    let requests = captured.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[0].0.ends_with("answerPreCheckoutQuery"));
    assert_eq!(
        requests[0].1,
        json!({"pre_checkout_query_id":"a","ok":true})
    );
    assert_eq!(
        requests[1].1,
        json!({"pre_checkout_query_id":"b","ok":false,"error_message":"out of stock"})
    );
    assert_eq!(
        requests[2].1["shipping_options"][0]["prices"][0]["amount"],
        100
    );
    assert_eq!(
        requests[3].1,
        json!({"shipping_query_id":"d","ok":false,"error_message":"not available"})
    );
}

#[tokio::test]
async fn unit_payment_operations_do_not_report_false_as_success() {
    use nyagram::{api::Error as ApiError, feature::payments::PaymentService};
    let mock = server(|_| async { response(json!({"ok":true,"result":false})) }).await;
    let service = PaymentService::new(Bot::with_base_url("1:test", &mock.url).unwrap());
    assert!(!service.approve_pre_checkout("a").await.unwrap());
    assert!(matches!(
        service.answer_pre_checkout("b", None).await,
        Err(nyagram::Error::Api(ApiError::UnexpectedResult(
            "answerPreCheckoutQuery"
        )))
    ));
    assert!(matches!(
        service.refund_stars(1, "charge").await,
        Err(nyagram::Error::Api(ApiError::UnexpectedResult(
            "refundStarPayment"
        )))
    ));
}

#[tokio::test]
async fn chat_action_guard_can_be_stopped_and_awaited() {
    use nyagram::{api::ChatAction, feature::system::ChatActionService};
    let arrived = Arc::new(tokio::sync::Notify::new());
    let signal = arrived.clone();
    let seen = Arc::new(AtomicUsize::new(0));
    let calls = seen.clone();
    let mock = server(move |request| {
        let signal = signal.clone();
        let calls = calls.clone();
        async move {
            assert!(request.uri().path().ends_with("sendChatAction"));
            calls.fetch_add(1, Ordering::SeqCst);
            signal.notify_one();
            response(json!({"ok":true,"result":true}))
        }
    })
    .await;
    let service = ChatActionService::new(Bot::with_base_url("1:test", &mock.url).unwrap());
    let guard = service.start(1, ChatAction::Typing);
    tokio::time::timeout(Duration::from_secs(1), arrived.notified())
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(1), guard.stop())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn broadcast_message_forwards_without_buttons_and_copies_with_buttons() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = captured.clone();
    let mock=server(move|request|{let sink=sink.clone();async move{
        let path=request.uri().path().to_owned();let bytes=axum::body::to_bytes(request.into_body(),4096).await.unwrap();
        let body:serde_json::Value=serde_json::from_slice(&bytes).unwrap();let forward=path.ends_with("forwardMessage");sink.lock().unwrap().push((path,body));
        response(if forward {json!({"ok":true,"result":{"message_id":2,"date":1,"chat":{"id":1,"type":"private"}}})}else{json!({"ok":true,"result":{"message_id":2}})})
    }}).await;
    let service =
        BroadcastManager::new(Bot::with_base_url("1:test", &mock.url).unwrap(), 1, 10000).unwrap();
    let forward = service
        .message([1], 2, 3, None, std::future::pending())
        .await
        .unwrap();
    assert_eq!(forward.delivered, 1);
    let keyboard =
        InlineKeyboardMarkup::create_single(InlineKeyboardButton::callback("Open", "open"));
    let copy = service
        .message([1], 2, 3, Some(keyboard), std::future::pending())
        .await
        .unwrap();
    assert_eq!(copy.delivered, 1);
    let requests = captured.lock().unwrap();
    assert!(requests[0].0.ends_with("forwardMessage"));
    assert!(requests[1].0.ends_with("copyMessage"));
    assert_eq!(requests[0].1["from_chat_id"], 2);
    assert_eq!(requests[1].1["message_id"], 3);
    assert_eq!(
        requests[1].1["reply_markup"]["inline_keyboard"][0][0]["callback_data"],
        "open"
    );
}

#[tokio::test]
async fn callback_context_does_not_silently_accept_false_acknowledgements_or_edits() {
    use nyagram::{api::Error as ApiError, Handler, Nyagram};
    let mock = server(|_| async { response(json!({"ok":true,"result":false})) }).await;
    let app = Nyagram::new(Bot::with_base_url("1:test", &mock.url).unwrap())
        .handler(Handler::callback("edit", |ctx| async move {
            ctx.edit("text").await
        }))
        .handler(Handler::callback("ack", |ctx| async move {
            ctx.answer_callback(None).await
        }))
        .build()
        .unwrap();
    for (data, method) in [("edit", "editMessageText"), ("ack", "answerCallbackQuery")] {
        let update=serde_json::from_value(json!({"update_id":1,"callback_query":{"id":"q","chat_instance":"c","from":{"id":1,"is_bot":false,"first_name":"A"},"data":data,"inline_message_id":"inline"}})).unwrap();
        assert!(
            matches!(app.dispatch(update).await,Err(nyagram::Error::Api(ApiError::UnexpectedResult(actual))) if actual==method)
        );
    }
}

#[tokio::test]
async fn context_actions_validate_before_sending_and_preserve_telegram_payloads() {
    use nyagram::{api::Error as ApiError, Error, Handler, Nyagram};

    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = captured.clone();
    let mock = server(move |request| {
        let sink = sink.clone();
        async move {
            let path = request.uri().path().to_owned();
            let bytes = axum::body::to_bytes(request.into_body(), 8192)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            sink.lock().unwrap().push((path, body));
            response(json!({"ok":true,"result":true}))
        }
    })
    .await;
    let app = Nyagram::new(Bot::with_base_url("1:test", &mock.url).unwrap())
        .handler(Handler::callback("actions", |ctx| async move {
            for result in [
                ctx.answer_callback_alert("x".repeat(201)).await,
                ctx.react("").await,
                ctx.set_draft(0, "draft").await,
            ] {
                assert!(matches!(
                    result,
                    Err(Error::Api(ApiError::Configuration(_)))
                ));
            }
            assert!(ctx.answer_callback_toast("toast").await?);
            assert!(ctx.answer_callback_alert("alert").await?);
            assert!(ctx.react("👍").await?);
            assert!(ctx.set_draft(7, "draft").await?);
            assert!(ctx.clear_draft(7).await?);
            assert!(ctx.delete_current_message().await?);
            Ok(())
        }))
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({
        "update_id": 1,
        "callback_query": {
            "id": "q", "chat_instance": "c", "data": "actions",
            "from": {"id": 42, "is_bot": false, "first_name": "A"},
            "message": {
                "message_id": 9, "message_thread_id": 5, "date": 1,
                "chat": {"id": 42, "type": "private"}
            }
        }
    }))
    .unwrap();
    assert!(app.dispatch(update).await.unwrap());

    let expected = [
        (
            "answerCallbackQuery",
            json!({"callback_query_id":"q","show_alert":false,"text":"toast"}),
        ),
        (
            "answerCallbackQuery",
            json!({"callback_query_id":"q","show_alert":true,"text":"alert"}),
        ),
        (
            "setMessageReaction",
            json!({"chat_id":42,"message_id":9,"reaction":[{"type":"emoji","emoji":"👍"}]}),
        ),
        (
            "sendMessageDraft",
            json!({"chat_id":42,"message_thread_id":5,"draft_id":7,"text":"draft"}),
        ),
        (
            "sendMessageDraft",
            json!({"chat_id":42,"message_thread_id":5,"draft_id":7,"text":""}),
        ),
        ("deleteMessage", json!({"chat_id":42,"message_id":9})),
    ];
    let requests = captured.lock().unwrap();
    assert_eq!(requests.len(), expected.len());
    for ((path, body), (method, payload)) in requests.iter().zip(expected) {
        assert!(path.ends_with(method));
        assert_eq!(*body, payload);
    }
}

#[tokio::test]
async fn menu_reply_validates_text_and_keeps_the_topic_and_keyboard() {
    use nyagram::{api::Error as ApiError, ui::Menu, Error, Handler, Nyagram};

    let calls = Arc::new(AtomicUsize::new(0));
    let sink = calls.clone();
    let mock = server(move |request| {
        let sink = sink.clone();
        async move {
            sink.fetch_add(1, Ordering::SeqCst);
            assert!(request.uri().path().ends_with("/sendMessage"));
            let bytes = axum::body::to_bytes(request.into_body(), 8192).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                body,
                json!({
                    "chat_id":42, "message_thread_id":5, "text":"Choose",
                    "reply_markup":{"inline_keyboard":[[{"text":"Next","callback_data":"ui:main:next"}]]}
                })
            );
            response(json!({"ok":true,"result":{"message_id":9,"date":1,"chat":{"id":42,"type":"private"}}}))
        }
    }).await;
    let app = Nyagram::new(Bot::with_base_url("1:test", &mock.url).unwrap())
        .handler(Handler::command("/menu", |ctx| async move {
            let blank = Menu::new("main", "", vec![])?;
            assert!(matches!(
                blank.reply(&ctx).await,
                Err(Error::Api(ApiError::Configuration(reason))) if reason.contains("text")
            ));
            Menu::new("main", "Choose", vec![(0, "Next".into(), "next".into())])?
                .reply(&ctx)
                .await
        }))
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({
        "update_id":1,
        "message":{
            "message_id":1, "date":1, "chat":{"id":42,"type":"private"},
            "from":{"id":42,"is_bot":false,"first_name":"Ada"},
            "message_thread_id":5, "text":"/menu"
        }
    }))
    .unwrap();
    assert!(app.dispatch(update).await.unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn already_closed_or_reopened_topics_keep_java_idempotent_behavior() {
    let mock = server(|_| async {
        response(
            json!({"ok":false,"error_code":400,"description":"Bad Request: TOPIC_NOT_MODIFIED"}),
        )
    })
    .await;
    let service = TopicService::new(
        Bot::with_base_url("1:test", &mock.url).unwrap(),
        InMemoryTopicIdCache::default(),
    );
    service.close(1, 7).await.unwrap();
    service.reopen(1, 7).await.unwrap();
    assert!(service.delete(1, 7).await.is_err());
}
