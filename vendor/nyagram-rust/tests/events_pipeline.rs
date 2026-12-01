use nyagram::{
    core::spi::{UpdateInterceptor, UpdateOutcome},
    event::EventType,
    pipeline::{CommandPipeline, CommandPostProcessor, CommandPreProcessor},
    prelude::*,
    BoxFuture,
};
use serde_json::json;
use std::sync::{Arc, Mutex};
type Log = Arc<Mutex<Vec<String>>>;
fn update(field: &str, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":1,field:{"message_id":1,"date":1,"chat":{"id":7,"type":"private"},"from":{"id":8,"is_bot":false,"first_name":"A"},"text":text}})).unwrap()
}
struct Hook(Log, &'static str, bool);
impl UpdateInterceptor for Hook {
    fn pre_handle(&self, _: Context) -> BoxFuture<Result<bool>> {
        self.0.lock().unwrap().push(format!("pre:{}", self.1));
        let yes = self.2;
        Box::pin(async move { Ok(yes) })
    }
    fn post_handle(&self, _: Context, outcome: UpdateOutcome) -> BoxFuture<()> {
        self.0
            .lock()
            .unwrap()
            .push(format!("post:{}:{outcome:?}", self.1));
        Box::pin(async {})
    }
}
struct Before(Log);
impl CommandPreProcessor for Before {
    fn process(&self, _: Context) -> BoxFuture<Result<bool>> {
        self.0.lock().unwrap().push("before".into());
        Box::pin(async { Ok(true) })
    }
}
struct After(Log);
impl CommandPostProcessor for After {
    fn process(&self, _: Context, success: bool) -> BoxFuture<Result<()>> {
        self.0.lock().unwrap().push(format!("after:{success}"));
        Box::pin(async { Ok(()) })
    }
}
#[tokio::test]
async fn interceptors_wrap_pipeline_and_unwind_in_reverse_order_on_error() {
    let log = Log::default();
    let sink = log.clone();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .interceptor(Hook(log.clone(), "a", true))
        .interceptor(Hook(log.clone(), "b", true))
        .middleware(
            CommandPipeline::new()
                .before(Before(log.clone()))
                .after(After(log.clone())),
        )
        .handler(Handler::command("/fail", move |_| {
            let sink = sink.clone();
            async move {
                sink.lock().unwrap().push("handler".into());
                Err(Error::Argument("bad".into()))
            }
        }))
        .build()
        .unwrap();
    assert!(app.dispatch(update("message", "/fail")).await.is_err());
    let lines = log.lock().unwrap();
    assert_eq!(
        &lines[..5],
        ["pre:a", "pre:b", "before", "handler", "after:false"]
    );
    assert!(lines[5].starts_with("post:b:Failed"));
    assert!(lines[6].starts_with("post:a:Failed"));
}
#[tokio::test]
async fn stopping_interceptor_does_not_call_handlers() {
    let log = Log::default();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .interceptor(Hook(log.clone(), "stop", false))
        .handler(Handler::fallback(|_| async { panic!("stopped") }))
        .build()
        .unwrap();
    assert!(!app.dispatch(update("message", "text")).await.unwrap());
    assert_eq!(*log.lock().unwrap(), ["pre:stop", "post:stop:Unmatched"]);
}
#[tokio::test]
async fn edited_messages_are_events_and_do_not_repeat_commands() {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let a = count.clone();
    let b = count.clone();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command("/start", |_| async {
            panic!("must not repeat command")
        }))
        .handler(Handler::event(EventType::EditedMessage, move |ctx| {
            let a = a.clone();
            async move {
                assert_eq!(ctx.text(), Some("/start"));
                assert_eq!(ctx.chat_id()?, 7);
                let value: serde_json::Value = ctx.event_data()?;
                assert_eq!(value["message_id"], 1);
                a.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Err(Error::Argument("first subscriber failed".into()))
            }
        }))
        .handler(Handler::event(EventType::EditedMessage, move |_| {
            let b = b.clone();
            async move {
                b.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        }))
        .build()
        .unwrap();
    assert!(app.allowed_updates().contains(&"edited_message".into()));
    assert!(app
        .dispatch(update("edited_message", "/start"))
        .await
        .is_err());
    assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 2);
}
#[tokio::test]
async fn fallback_receives_unknown_update_fields() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::fallback(|ctx| async move {
            assert_eq!(ctx.update.extra["future_update"]["value"], 42);
            Ok(())
        }))
        .build()
        .unwrap();
    assert!(app
        .dispatch(
            serde_json::from_value(json!({"update_id":1,"future_update":{"value":42}})).unwrap()
        )
        .await
        .unwrap());
}

#[test]
fn update_decodes_full_event_without_losing_unknown_fields() {
    let input = json!({
        "update_id": 19,
        "message": {
            "message_id": 5,
            "date": 1,
            "chat": {"id": 7, "type": "private"},
            "text": "Hello",
            "future_message_field": {"flag": true}
        },
        "future_update": {"payload": 42}
    });
    let update: Update = serde_json::from_value(input).unwrap();
    let decoded: serde_json::Value = update.decode().unwrap();
    assert_eq!(decoded["future_update"]["payload"], 42);
    assert_eq!(decoded["message"]["message_id"], 5);
    assert_eq!(decoded["message"]["future_message_field"]["flag"], true);
}

struct PanickingPost(Log);
impl CommandPostProcessor for PanickingPost {
    fn process(&self, _: Context, _: bool) -> BoxFuture<Result<()>> {
        self.0.lock().unwrap().push("post-panic".into());
        panic!("postprocessor exploded")
    }
}
struct PanickingHook {
    log: Log,
    pre: bool,
    post: bool,
}
impl UpdateInterceptor for PanickingHook {
    fn pre_handle(&self, _: Context) -> BoxFuture<Result<bool>> {
        self.log.lock().unwrap().push("pre:panic-hook".into());
        if self.pre {
            panic!("pre interceptor exploded");
        }
        Box::pin(async { Ok(true) })
    }
    fn post_handle(&self, _: Context, _: UpdateOutcome) -> BoxFuture<()> {
        self.log.lock().unwrap().push("post:panic-hook".into());
        if self.post {
            panic!("post interceptor exploded");
        }
        Box::pin(async {})
    }
}
#[tokio::test]
async fn handler_panics_after_await_run_cleanup_and_leave_dispatcher_usable() {
    let log = Log::default();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .interceptor(Hook(log.clone(), "outer", true))
        .middleware(CommandPipeline::new().after(After(log.clone())))
        .handler(Handler::command("/panic", |_| async {
            tokio::task::yield_now().await;
            panic!("handler exploded")
        }))
        .handler(Handler::command("/ok", |_| async { Ok(()) }))
        .build()
        .unwrap();
    assert!(
        matches!(app.dispatch(update("message","/panic")).await,Err(Error::Task(message)) if message.contains("handler exploded"))
    );
    let lines = log.lock().unwrap().clone();
    assert_eq!(lines[1], "after:false");
    assert!(lines[2].contains("Failed"));
    assert!(app.dispatch(update("message", "/ok")).await.unwrap());
}
#[tokio::test]
async fn panic_while_constructing_a_handler_future_becomes_a_task_error() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command(
            "/panic",
            |_| -> std::future::Ready<Result<()>> { panic!("construction exploded") },
        ))
        .build()
        .unwrap();
    assert!(
        matches!(app.dispatch(update("message","/panic")).await,Err(Error::Task(message)) if message.contains("construction exploded"))
    );
}
#[tokio::test]
async fn postprocessor_panics_do_not_skip_cleanup_or_replace_primary_errors() {
    for fail in [false, true] {
        let log = Log::default();
        let app = Nyagram::new(Bot::new("1:test").unwrap())
            .middleware(
                CommandPipeline::new()
                    .after(After(log.clone()))
                    .after(PanickingPost(log.clone())),
            )
            .handler(Handler::command("/run", move |_| async move {
                if fail {
                    Err(Error::Argument("primary".into()))
                } else {
                    Ok(())
                }
            }))
            .build()
            .unwrap();
        let error = app.dispatch(update("message", "/run")).await.unwrap_err();
        if fail {
            assert!(matches!(error,Error::Argument(message) if message=="primary"));
        } else {
            assert!(matches!(error, Error::Task(_)));
        }
        assert_eq!(log.lock().unwrap()[0], "post-panic");
        assert_eq!(log.lock().unwrap()[1], format!("after:{}", !fail));
    }
}
#[tokio::test]
async fn interceptor_panics_still_unwind_other_entered_interceptors() {
    for (pre, post) in [(true, false), (false, true)] {
        let log = Log::default();
        let app = Nyagram::new(Bot::new("1:test").unwrap())
            .interceptor(Hook(log.clone(), "outer", true))
            .interceptor(PanickingHook {
                log: log.clone(),
                pre,
                post,
            })
            .handler(Handler::command("/run", |_| async { Ok(()) }))
            .build()
            .unwrap();
        assert!(matches!(
            app.dispatch(update("message", "/run")).await,
            Err(Error::Task(_))
        ));
        let lines = log.lock().unwrap();
        assert_eq!(lines[2], "post:panic-hook");
        assert!(lines[3].starts_with("post:outer:"));
    }
}
struct PanickingFeedback;
impl ErrorHandler for PanickingFeedback {
    fn handle(&self, _: Context, _: &Error) -> BoxFuture<Result<()>> {
        panic!("feedback exploded")
    }
}
#[tokio::test]
async fn failing_error_feedback_preserves_the_original_handler_error() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .error_handler(PanickingFeedback)
        .handler(Handler::command("/fail", |_| async {
            Err(Error::Argument("original".into()))
        }))
        .build()
        .unwrap();
    assert!(
        matches!(app.dispatch_with_feedback(update("message","/fail")).await,Err(Error::Argument(message)) if message=="original")
    );
}
#[tokio::test]
async fn a_panicking_event_subscriber_does_not_skip_the_next_subscriber() {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = count.clone();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::event(EventType::Message, |_| async {
            panic!("event exploded")
        }))
        .handler(Handler::event(EventType::Message, move |_| {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        }))
        .build()
        .unwrap();
    assert!(matches!(
        app.dispatch(update("message", "hello")).await,
        Err(Error::Task(_))
    ));
    assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_permission_provider_panic_is_isolated_to_its_event_handler() {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = count.clone();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .permission_checker(|_, _| -> std::future::Ready<Result<bool>> {
            panic!("provider exploded")
        })
        .handler(Handler::event(EventType::Message, |_| async { Ok(()) }).permission("protected"))
        .handler(Handler::event(EventType::Message, move |_| {
            let seen = seen.clone();
            async move {
                seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        }))
        .build()
        .unwrap();
    assert!(matches!(
        app.dispatch(update("message", "hello")).await,
        Err(Error::Task(_))
    ));
    assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
}
struct PanickingBefore;
impl CommandPreProcessor for PanickingBefore {
    fn process(&self, _: Context) -> BoxFuture<Result<bool>> {
        panic!("preprocessor exploded")
    }
}
#[tokio::test]
async fn a_preprocessor_panic_still_runs_postprocessors() {
    let log = Log::default();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .middleware(
            CommandPipeline::new()
                .before(PanickingBefore)
                .after(After(log.clone())),
        )
        .handler(Handler::command("/run", |_| async {
            panic!("must not run")
        }))
        .build()
        .unwrap();
    assert!(matches!(
        app.dispatch(update("message", "/run")).await,
        Err(Error::Task(_))
    ));
    assert_eq!(*log.lock().unwrap(), ["after:false"]);
}
