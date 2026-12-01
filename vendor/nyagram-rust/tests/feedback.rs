#![cfg(feature = "macros")]
use nyagram::prelude::*;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{timeout, Duration},
};

#[command("/greet", aliases = ["/hello"])]
async fn greet(
    calls: State<AtomicUsize>,
    #[arg] name: String,
    #[flag(short = 'l')] loud: bool,
) -> Result<()> {
    let _ = (name, loud);
    calls.fetch_add(1, Ordering::SeqCst);
    Ok(())
}
struct Controller {
    calls: Arc<AtomicUsize>,
}
#[bot_controller]
impl Controller {
    #[command("/admin ban", aliases = ["/ban"])]
    async fn ban(
        &self,
        #[arg] id: i64,
        #[arg] reason: Option<String>,
        #[flag] silent_mode: bool,
    ) -> Result<()> {
        let _ = (id, reason, silent_mode);
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
fn message(id: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"chat":{"id":99,"type":"supergroup"},"message_thread_id":17,"from":{"id":7,"is_bot":false,"first_name":"Test"},"text":text}})).unwrap()
}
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
                        .into(),
                    serde_json::from_slice(&bytes[end + 4..end + 4 + length]).unwrap(),
                );
            }
        }
    }
}
async fn respond(socket: &mut TcpStream, body: Value) {
    let body = body.to_string();
    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
}
fn sent_message() -> Value {
    json!({"ok":true,"result":{"message_id":100,"date":1,"chat":{"id":99,"type":"supergroup"}}})
}
async fn server(count: usize, fail: bool) -> (Bot, tokio::task::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for _ in 0..count {
            let (mut socket, _) = timeout(Duration::from_secs(3), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let (path, body) = read_request(&mut socket).await;
            assert!(path == "/bot1:test/sendMessage" || path == "/bot1:test/answerCallbackQuery");
            requests.push(body);
            respond(
                &mut socket,
                if fail {
                    json!({"ok":false,"error_code":403,"description":"blocked"})
                } else if path.ends_with("/answerCallbackQuery") {
                    json!({"ok":true,"result":true})
                } else {
                    sent_message()
                },
            )
            .await;
        }
        requests
    });
    (bot, task)
}
async fn dispatch(dispatcher: &nyagram::Dispatcher, text: &str) -> Result<bool> {
    timeout(
        Duration::from_secs(3),
        dispatcher.dispatch_with_feedback(message(1, text)),
    )
    .await
    .unwrap()
}
#[tokio::test]
async fn free_command_argument_errors_send_usage_without_running_the_handler() {
    let (bot, requests) = server(4, false).await;
    let dispatcher = Nyagram::new(bot)
        .state(AtomicUsize::new(0))
        .command(greet)
        .build()
        .unwrap();
    for text in [
        "/greet",
        "/hello Alice extra",
        "/greet Alice -l --loud",
        "/greet \"unfinished",
    ] {
        assert!(matches!(
            dispatch(&dispatcher, text).await,
            Err(Error::Argument(_))
        ));
    }
    assert!(dispatch(&dispatcher, "/greet Alice -l").await.unwrap());
    for body in requests.await.unwrap() {
        assert_eq!(
            body,
            json!({"chat_id":99,"message_thread_id":17,"text":"Неверные аргументы.\nИспользование: /greet <name> [-l]"})
        );
    }
}
#[tokio::test]
async fn controller_type_errors_show_nested_command_and_optional_parameters() {
    let calls = Arc::new(AtomicUsize::new(0));
    let (bot, requests) = server(1, false).await;
    let dispatcher = Nyagram::new(bot)
        .controller(Controller {
            calls: calls.clone(),
        })
        .build()
        .unwrap();
    assert!(matches!(
        dispatch(&dispatcher, "/ban not-a-number").await,
        Err(Error::Argument(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let requests = requests.await.unwrap();
    assert_eq!(
        requests[0]["text"],
        "Неверные аргументы.\nИспользование: /admin ban <id> [reason] [--silent-mode]"
    );
}
#[tokio::test]
async fn feedback_delivery_failure_preserves_the_original_argument_error() {
    let (bot, requests) = server(1, true).await;
    let dispatcher = Nyagram::new(bot)
        .command(greet)
        .state(AtomicUsize::new(0))
        .build()
        .unwrap();
    assert!(matches!(
        dispatch(&dispatcher, "/greet").await,
        Err(Error::Argument(_))
    ));
    assert_eq!(requests.await.unwrap().len(), 1);
}
#[tokio::test]
async fn low_level_dispatch_and_internal_errors_do_not_send_feedback() {
    // A pending listener makes accidental network feedback time out this test.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let dispatcher = Nyagram::new(bot)
        .state(AtomicUsize::new(0))
        .command(greet)
        .handler(Handler::command("/private", |_| async { Ok(()) }).permission("admin"))
        .handler(Handler::command("/internal", |_| async {
            Err(Error::MissingState("secret internals"))
        }))
        .handler(Handler::callback("item:{id}", |ctx| async move {
            let _: i64 = ctx.variable("id")?;
            Ok(())
        }))
        .permission_checker(|_, _| async { Ok(false) })
        .build()
        .unwrap();
    assert!(matches!(
        dispatcher.dispatch(message(1, "/greet")).await,
        Err(Error::Argument(_))
    ));
    assert!(matches!(
        dispatcher
            .dispatch(message(1, "/private \"unfinished"))
            .await,
        Err(Error::PermissionDenied(_))
    ));
    assert!(matches!(
        dispatch(&dispatcher, "/internal").await,
        Err(Error::MissingState(_))
    ));
    assert!(!dispatch(&dispatcher, "/unknown").await.unwrap());
    let callback = serde_json::from_value(json!({"update_id":2,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":7,"is_bot":false,"first_name":"Test"},"data":"item:invalid"}})).unwrap();
    assert!(matches!(
        timeout(Duration::from_secs(3), dispatcher.dispatch(callback))
            .await
            .unwrap(),
        Err(Error::Argument(_))
    ));
    assert!(timeout(Duration::from_millis(20), listener.accept())
        .await
        .is_err());
}
#[test]
fn generated_usage_excludes_injected_parameters_and_supports_manual_handlers() {
    assert_eq!(greet().usage.as_deref(), Some("/greet <name> [-l]"));
    let handler = Handler::command("/manual", |_| async { Ok(()) }).usage("/manual <custom>");
    assert_eq!(handler.usage.as_deref(), Some("/manual <custom>"));
}
#[cfg(feature = "polling")]
#[tokio::test]
async fn polling_automatically_sends_argument_feedback() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut pending = Vec::new();
        let mut polled = false;
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (path, body) = read_request(&mut socket).await;
            if path.ends_with("/getUpdates") {
                if polled {
                    pending.push(socket);
                } else {
                    polled = true;
                    respond(
                        &mut socket,
                        json!({"ok":true,"result":[message(1, "/greet")]}),
                    )
                    .await;
                }
            } else {
                assert!(path.ends_with("/sendMessage"));
                assert_eq!(
                    body["text"],
                    "Неверные аргументы.\nИспользование: /greet <name> [-l]"
                );
                respond(&mut socket, sent_message()).await;
                stop.send(()).unwrap();
                break;
            }
        }
    });
    let app = Nyagram::new(bot)
        .check_updates(false)
        .bot_username("testbot")
        .state(AtomicUsize::new(0))
        .command(greet);
    timeout(
        Duration::from_secs(3),
        app.run_until(async {
            stopped.await.unwrap();
        }),
    )
    .await
    .unwrap()
    .unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn access_denials_send_safe_feedback_instead_of_internal_permission_names() {
    let (bot, requests) = server(2, false).await;
    let dispatcher = Nyagram::new(bot)
        .handler(
            Handler::command("/private", |_| async { Ok(()) }).permission("secret.permission.name"),
        )
        .handler(Handler::command("/level", |_| async { Ok(()) }).level(10, 20))
        .permission_checker(|_, _| async { Ok(false) })
        .level_provider(|_| async { Ok(0) })
        .build()
        .unwrap();
    assert!(matches!(
        dispatch(&dispatcher, "/private").await,
        Err(Error::PermissionDenied(_))
    ));
    assert!(matches!(
        dispatch(&dispatcher, "/level").await,
        Err(Error::LevelDenied)
    ));
    for request in requests.await.unwrap() {
        assert_eq!(request["text"], "Недостаточно прав для этого действия.");
    }
}
#[tokio::test]
async fn rate_limit_feedback_includes_wait_time_and_later_recovers() {
    let (bot, requests) = server(1, false).await;
    let dispatcher = Nyagram::new(bot)
        .handler(
            Handler::command("/limited", |_| async { Ok(()) })
                .rate_limit(1, Duration::from_secs(1)),
        )
        .build()
        .unwrap();
    assert!(dispatch(&dispatcher, "/limited").await.unwrap());
    assert!(matches!(
        dispatch(&dispatcher, "/limited").await,
        Err(Error::RateLimited)
    ));
    assert_eq!(
        requests.await.unwrap()[0]["text"],
        "Слишком часто. Повторите через 1 сек."
    );
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert!(dispatch(&dispatcher, "/limited").await.unwrap());
}
#[tokio::test]
async fn invalid_callback_variables_are_acknowledged_with_an_error_notification() {
    let (bot, requests) = server(1, false).await;
    let dispatcher = Nyagram::new(bot)
        .handler(Handler::callback("item:{id}", |ctx| async move {
            let _: i64 = ctx.variable("id")?;
            Ok(())
        }))
        .build()
        .unwrap();
    let callback = serde_json::from_value(json!({"update_id":2,"callback_query":{"chat_instance":"test-chat","id":"query-id","from":{"id":7,"is_bot":false,"first_name":"Test"},"data":"item:invalid"}})).unwrap();
    assert!(matches!(
        timeout(
            Duration::from_secs(3),
            dispatcher.dispatch_with_feedback(callback)
        )
        .await
        .unwrap(),
        Err(Error::Argument(_))
    ));
    assert_eq!(
        requests.await.unwrap()[0],
        json!({"callback_query_id":"query-id", "text":"Некорректные данные кнопки. Откройте меню заново."})
    );
}
struct CustomErrorHandler(Arc<AtomicUsize>);
impl ErrorHandler for CustomErrorHandler {
    fn handle(&self, _ctx: Context, _error: &Error) -> nyagram::BoxFuture<Result<()>> {
        let calls = self.0.clone();
        Box::pin(async move {
            calls.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}
#[tokio::test]
async fn applications_can_replace_default_error_feedback() {
    let calls = Arc::new(AtomicUsize::new(0));
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .state(AtomicUsize::new(0))
        .command(greet)
        .error_handler(CustomErrorHandler(calls.clone()))
        .build()
        .unwrap();
    assert!(matches!(
        dispatch(&dispatcher, "/greet").await,
        Err(Error::Argument(_))
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[cfg(feature = "i18n")]
#[tokio::test]
async fn default_argument_feedback_uses_the_telegram_users_language() {
    let (bot, requests) = server(1, false).await;
    let dispatcher = Nyagram::new(bot)
        .state(AtomicUsize::new(0))
        .command(greet)
        .build()
        .unwrap();
    let mut update = message(1, "/greet");
    update
        .message
        .as_mut()
        .unwrap()
        .from
        .as_mut()
        .unwrap()
        .language_code = Some("en-US".into());
    assert!(matches!(
        timeout(
            Duration::from_secs(3),
            dispatcher.dispatch_with_feedback(update)
        )
        .await
        .unwrap(),
        Err(Error::Argument(_))
    ));
    assert_eq!(
        requests.await.unwrap()[0]["text"],
        "Invalid arguments.\nUsage: /greet <name> [-l]"
    );
}
#[cfg(feature = "i18n")]
#[tokio::test]
async fn localized_callback_errors_are_acknowledged_without_exposing_input() {
    let (bot, requests) = server(1, false).await;
    let dispatcher = Nyagram::new(bot)
        .handler(Handler::callback("item:{id}", |ctx| async move {
            let _: i64 = ctx.variable("id")?;
            Ok(())
        }))
        .build()
        .unwrap();
    let callback = serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"en-query","from":{"id":7,"is_bot":false,"first_name":"User","language_code":"en"},"data":"item:private-input"}})).unwrap();
    assert!(matches!(
        timeout(
            Duration::from_secs(3),
            dispatcher.dispatch_with_feedback(callback)
        )
        .await
        .unwrap(),
        Err(Error::Argument(_))
    ));
    assert_eq!(
        requests.await.unwrap()[0],
        json!({"callback_query_id":"en-query","text":"Invalid button data. Please open the menu again."})
    );
}
#[cfg(feature = "i18n")]
#[tokio::test]
async fn application_catalog_can_override_framework_error_messages() {
    let (bot, requests) = server(1, false).await;
    let translations = LocaleService::default()
        .with_json("en", r#"{"error":{"denied":"This action is restricted."}}"#)
        .unwrap();
    let dispatcher = Nyagram::new(bot)
        .i18n(translations)
        .handler(Handler::command("/private", |_| async { Ok(()) }).permission("admin"))
        .permission_checker(|_, _| async { Ok(false) })
        .build()
        .unwrap();
    let mut update = message(1, "/private");
    update
        .message
        .as_mut()
        .unwrap()
        .from
        .as_mut()
        .unwrap()
        .language_code = Some("en".into());
    assert!(matches!(
        timeout(
            Duration::from_secs(3),
            dispatcher.dispatch_with_feedback(update)
        )
        .await
        .unwrap(),
        Err(Error::PermissionDenied(_))
    ));
    assert_eq!(
        requests.await.unwrap()[0]["text"],
        "This action is restricted."
    );
}

#[tokio::test]
async fn feedback_uses_the_first_failing_event_subscribers_access_policy() {
    use nyagram::{event::EventType, security::AccessDeniedAction};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bot = Bot::with_base_url(
        "1:test",
        format!("http://{}", listener.local_addr().unwrap()),
    )
    .unwrap();
    let task = tokio::spawn(async move {
        if let Ok(Ok((mut socket, _))) =
            timeout(Duration::from_millis(150), listener.accept()).await
        {
            read_request(&mut socket).await;
            respond(&mut socket, sent_message()).await;
            1
        } else {
            0
        }
    });
    let app = Nyagram::new(bot)
        .permission_checker(|_, _| async { Ok(false) })
        .handler(
            Handler::event(EventType::Message, |_| async { Ok(()) })
                .permission("denied")
                .denied_action(AccessDeniedAction::Silent),
        )
        .handler(
            Handler::event(EventType::Message, |_| async { Ok(()) })
                .denied_action(AccessDeniedAction::Notify),
        )
        .build()
        .unwrap();
    assert!(matches!(
        app.dispatch_with_feedback(message(1, "hello")).await,
        Err(Error::PermissionDenied(_))
    ));
    assert_eq!(
        task.await.unwrap(),
        0,
        "the silent first failure must not inherit Notify from the later subscriber"
    );
}
