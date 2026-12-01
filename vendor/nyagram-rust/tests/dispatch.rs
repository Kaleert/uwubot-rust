#![cfg(feature = "macros")]
use nyagram::prelude::*;
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default, Clone)]
struct Events(Arc<Mutex<Vec<String>>>);
#[command("/ban", aliases = ["/block"])]
async fn ban(
    ctx: Context,
    events: State<Events>,
    #[arg] user: String,
    #[arg] duration: Duration,
    #[flag(short = 'f')] force: bool,
    #[arg] reason: Option<String>,
) -> Result<()> {
    events.0 .0.lock().unwrap().push(format!(
        "{} {user} {} {force} {reason:?}",
        ctx.user_id()?,
        duration.as_secs()
    ));
    Ok(())
}
#[command("/admin")]
async fn admin(events: State<Events>) -> Result<()> {
    events.0 .0.lock().unwrap().push("parent".into());
    Ok(())
}
#[command("/admin ban")]
async fn admin_ban(events: State<Events>) -> Result<()> {
    events.0 .0.lock().unwrap().push("child".into());
    Ok(())
}
#[callback("profile:open:{id}")]
async fn profile(events: State<Events>, #[var] id: i64) -> Result<()> {
    events.0 .0.lock().unwrap().push(format!("profile {id}"));
    Ok(())
}
#[command("/secret")]
#[permission("admin.ban")]
#[rate_limit(calls = 1, per = "1s")]
async fn secret(events: State<Events>) -> Result<()> {
    events.0 .0.lock().unwrap().push("secret".into());
    Ok(())
}
fn bot() -> Bot {
    Bot::new("123:test").unwrap()
}
fn update(id: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id": id, "message":{"message_id":id,"date":1,"from":{"id":7,"is_bot":false,"first_name":"Test"},"chat":{"id":9,"type":"private"},"text":text}})).unwrap()
}

#[tokio::test]
async fn extracts_alias_duration_flags_quotes_and_optional_arguments() {
    let data = Events::default();
    let dispatcher = Nyagram::new(bot())
        .state(data.clone())
        .command(ban)
        .build()
        .unwrap();
    assert!(dispatcher
        .dispatch(update(1, "/block @user 24h -f \"bad behaviour\""))
        .await
        .unwrap());
    assert!(dispatcher
        .dispatch(update(2, "/ban @user 30m --"))
        .await
        .unwrap());
    assert!(matches!(
        dispatcher.dispatch(update(3, "/ban @user wat")).await,
        Err(Error::Argument(_))
    ));
    assert!(matches!(
        dispatcher
            .dispatch(update(4, "/ban @user 1h --force -f"))
            .await,
        Err(Error::Argument(_))
    ));
    assert!(matches!(
        dispatcher.dispatch(update(5, "/ban @user 1h a b")).await,
        Err(Error::Argument(_))
    ));
    assert!(matches!(
        dispatcher.dispatch(update(6, "/ban \"unterminated")).await,
        Err(Error::Argument(_))
    ));
    assert!(dispatcher
        .dispatch(update(7, "/ban @user 1h -- --force"))
        .await
        .unwrap());
    assert!(dispatcher
        .dispatch(update(8, "/ban @user 1h -- --"))
        .await
        .unwrap());
    assert!(matches!(
        dispatcher
            .dispatch(update(9, "/ban @user 1h -- reason --"))
            .await,
        Err(Error::Argument(_))
    ));
    assert_eq!(
        *data.0.lock().unwrap(),
        [
            "7 @user 86400 true Some(\"bad behaviour\")",
            "7 @user 1800 false None",
            "7 @user 3600 false Some(\"--force\")",
            "7 @user 3600 false Some(\"--\")"
        ]
    );
}
#[tokio::test]
async fn longest_match_and_bot_mentions() {
    let data = Events::default();
    let dispatcher = Nyagram::new(bot())
        .bot_username("TestBot")
        .state(data.clone())
        .command(admin)
        .command(admin_ban)
        .build()
        .unwrap();
    assert!(dispatcher.dispatch(update(1, "/admin ban")).await.unwrap());
    assert!(dispatcher
        .dispatch(update(2, "/admin@TestBot"))
        .await
        .unwrap());
    assert!(!dispatcher
        .dispatch(update(3, "/admin@OtherBot"))
        .await
        .unwrap());
    assert!(!dispatcher
        .dispatch(update(4, "/administrator"))
        .await
        .unwrap());
    assert_eq!(*data.0.lock().unwrap(), ["child", "parent"]);
    assert!(!dispatcher
        .dispatch(update(5, "ordinary ' unmatched quote"))
        .await
        .unwrap());
}
#[tokio::test]
async fn callback_variables_are_typed() {
    let dispatcher = Nyagram::new(bot())
        .state(Events::default())
        .callback(profile)
        .build()
        .unwrap();
    for (data, expected) in [("profile:open:42", true), ("profile:open:", false)] {
        let update = serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":7,"is_bot":false,"first_name":"Test"},"data":data}})).unwrap();
        assert_eq!(dispatcher.dispatch(update).await.unwrap(), expected);
    }
    for data in ["profile:open:no", "profile:open:42:extra"] {
        let update = serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":7,"is_bot":false,"first_name":"Test"},"data":data}})).unwrap();
        assert!(matches!(
            dispatcher.dispatch(update).await,
            Err(Error::Argument(_))
        ));
    }
}
#[test]
fn rejects_duplicates_and_ambiguous_callbacks() {
    assert!(matches!(
        Nyagram::new(bot()).command(admin).command(admin).build(),
        Err(Error::Registration(_))
    ));
    assert!(Nyagram::new(bot())
        .command(ban)
        .handler(Handler::command("/block", |_| async { Ok(()) }))
        .build()
        .is_err());
    assert!(Nyagram::new(bot())
        .callback(profile)
        .handler(Handler::callback("profile:{action}:42", |_| async {
            Ok(())
        }))
        .build()
        .is_err());
    assert!(Nyagram::new(bot())
        .handler(Handler::callback("x:{id}:{id}", |_| async { Ok(()) }))
        .build()
        .is_err());
    assert!(Nyagram::new(bot()).concurrency(0).build().is_err());
}
#[tokio::test]
async fn permissions_fail_closed_and_limits_are_per_user() {
    assert!(Nyagram::new(bot()).command(secret).build().is_err());
    let denied = Nyagram::new(bot())
        .state(Events::default())
        .command(secret)
        .permission_checker(|_, _| async { Ok(false) })
        .build()
        .unwrap();
    assert!(matches!(
        denied.dispatch(update(1, "/secret")).await,
        Err(Error::PermissionDenied(_))
    ));
    let allowed = Nyagram::new(bot())
        .state(Events::default())
        .command(secret)
        .permission_checker(|_, permission| async move { Ok(permission == "admin.ban") })
        .build()
        .unwrap();
    assert!(allowed.dispatch(update(1, "/secret")).await.unwrap());
    assert!(matches!(
        allowed.dispatch(update(2, "/secret")).await,
        Err(Error::RateLimited)
    ));
    let mut other = update(3, "/secret");
    other.message.as_mut().unwrap().from.as_mut().unwrap().id = 8;
    assert!(allowed.dispatch(other).await.unwrap());
}
#[tokio::test]
async fn missing_state_is_an_error() {
    let dispatcher = Nyagram::new(bot()).command(admin).build().unwrap();
    assert!(matches!(
        dispatcher.dispatch(update(1, "/admin")).await,
        Err(Error::MissingState(_))
    ));
}
struct Trace(Arc<Mutex<Vec<&'static str>>>);
impl Middleware for Trace {
    fn handle(&self, ctx: Context, next: Next) -> nyagram::BoxFuture<Result<()>> {
        let trace = self.0.clone();
        Box::pin(async move {
            trace.lock().unwrap().push("before");
            next.run(ctx).await?;
            trace.lock().unwrap().push("after");
            Ok(())
        })
    }
}
#[tokio::test]
async fn middleware_wraps_handler() {
    let trace = Arc::new(Mutex::new(Vec::new()));
    let handler_trace = trace.clone();
    let dispatcher = Nyagram::new(bot())
        .middleware(Trace(trace.clone()))
        .handler(Handler::command("/trace", move |_| {
            let trace = handler_trace.clone();
            async move {
                trace.lock().unwrap().push("handler");
                Ok(())
            }
        }))
        .build()
        .unwrap();
    dispatcher.dispatch(update(1, "/trace")).await.unwrap();
    assert_eq!(*trace.lock().unwrap(), ["before", "handler", "after"]);
}
#[tokio::test]
async fn same_session_is_serialized() {
    let running = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = running.clone();
    let dispatcher = Nyagram::new(bot())
        .handler(Handler::command("/slow", move |_| {
            let counter = counter.clone();
            async move {
                assert_eq!(counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst), 0);
                tokio::time::sleep(Duration::from_millis(10)).await;
                counter.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        }))
        .build()
        .unwrap();
    let (a, b) = tokio::join!(
        dispatcher.dispatch(update(1, "/slow")),
        dispatcher.dispatch(update(2, "/slow"))
    );
    a.unwrap();
    b.unwrap();
}
#[test]
fn tokenizer_and_duration_boundaries() {
    use nyagram::{tokenize, FromArgument};
    assert_eq!(
        tokenize("a '' \"b c\" d\\ e").unwrap(),
        ["a", "", "b c", "d e"]
    );
    assert!(tokenize("x\\").is_err());
    assert!(Duration::from_argument("18446744073709551615d").is_err());
    assert!(Duration::from_argument("-1h").is_err());
}
