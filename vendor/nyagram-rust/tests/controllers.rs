#![cfg(feature = "macros")]
use nyagram::prelude::*;
use serde_json::json;
use std::sync::{Arc, Mutex};

struct Settings {
    suffix: &'static str,
}
// Deliberately not Clone: handlers share this instance through Arc.
struct UserController {
    events: Arc<Mutex<Vec<String>>>,
    prefix: &'static str,
}
#[bot_controller]
impl UserController {
    fn record(&self, text: impl Into<String>) {
        self.events.lock().unwrap().push(text.into());
    }

    #[command("/greet", aliases = ["/hello"], description = "Greet a user")]
    async fn greet(
        &self,
        settings: State<Settings>,
        #[arg] name: String,
        #[flag(short = 'l')] loud: bool,
    ) -> Result<()> {
        let text = format!("{} {name}{}", self.prefix, settings.suffix);
        self.record(if loud { text.to_uppercase() } else { text });
        Ok(())
    }

    #[nyagram::callback("user:open:{id}")]
    async fn open(&self, #[var] id: i64) -> Result<()> {
        self.record(format!("user {id}"));
        Ok(())
    }

    #[command("/private")]
    #[permission("user.private")]
    #[rate_limit(calls = 1, per = "1m")]
    async fn private(&self) -> Result<()> {
        self.record("private");
        Ok(())
    }

    #[cfg(any())]
    #[command("/disabled")]
    async fn disabled(&self, #[arg] unknown: MissingType) -> Result<()> {
        missing_function(unknown).await
    }

    #[cfg(feature = "fsm")]
    #[command("/register")]
    async fn register(&self, session: Session<Registration>) -> Result<()> {
        session.set_state(Registration::Name).await
    }

    #[cfg(feature = "fsm")]
    #[state(Registration::Name)]
    async fn name(&self, ctx: Context, session: Session<Registration>) -> Result<()> {
        self.record(format!("registered {}", ctx.text().unwrap()));
        session.clear().await?;
        Ok(())
    }
}
#[cfg(feature = "fsm")]
#[derive(serde::Serialize, serde::Deserialize)]
enum Registration {
    Name,
}
fn controller(events: Arc<Mutex<Vec<String>>>) -> UserController {
    UserController {
        events,
        prefix: "Hello",
    }
}
fn bot() -> Bot {
    Bot::new("1:test").unwrap()
}
fn message(id: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"User"},"text":text}})).unwrap()
}
fn app(events: Arc<Mutex<Vec<String>>>) -> Nyagram {
    Nyagram::new(bot())
        .state(Settings { suffix: "!" })
        .controller(controller(events))
        .permission_checker(|_, p| async move { Ok(p == "user.private") })
}
#[tokio::test]
async fn controller_uses_fields_extractors_aliases_and_callback_variables() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let dispatcher = app(events.clone()).build().unwrap();
    dispatcher
        .dispatch(message(1, "/hello Alice -l"))
        .await
        .unwrap();
    let callback = serde_json::from_value(json!({"update_id":2,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":1,"is_bot":false,"first_name":"User"},"data":"user:open:42"}})).unwrap();
    dispatcher.dispatch(callback).await.unwrap();
    assert_eq!(*events.lock().unwrap(), ["HELLO ALICE!", "user 42"]);
    assert!(!dispatcher.dispatch(message(3, "/disabled")).await.unwrap());
}
#[tokio::test]
async fn controller_permissions_and_rate_limits_are_enforced() {
    let events = Arc::new(Mutex::new(Vec::new()));
    assert!(Nyagram::new(bot())
        .controller(controller(events.clone()))
        .build()
        .is_err());
    let denied = Nyagram::new(bot())
        .controller(controller(events.clone()))
        .permission_checker(|_, _| async { Ok(false) })
        .build()
        .unwrap();
    assert!(matches!(
        denied.dispatch(message(1, "/private")).await,
        Err(Error::PermissionDenied(_))
    ));
    assert!(events.lock().unwrap().is_empty());
    let dispatcher = app(events.clone()).build().unwrap();
    dispatcher.dispatch(message(2, "/private")).await.unwrap();
    assert!(matches!(
        dispatcher.dispatch(message(3, "/private")).await,
        Err(Error::RateLimited)
    ));
    assert_eq!(*events.lock().unwrap(), ["private"]);
}
#[test]
fn controllers_share_registration_validation_with_free_handlers() {
    let events = Arc::new(Mutex::new(Vec::new()));
    assert!(app(events.clone())
        .handler(Handler::command("/hello", |_| async { Ok(()) }))
        .build()
        .is_err());
    assert!(app(events.clone())
        .controller(controller(events))
        .build()
        .is_err());
}
#[test]
fn controller_ownership_is_released_with_the_dispatcher() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let dispatcher = app(events.clone()).build().unwrap();
    let other = dispatcher.clone();
    assert_eq!(Arc::strong_count(&events), 2);
    drop(dispatcher);
    assert_eq!(Arc::strong_count(&events), 2);
    drop(other);
    assert_eq!(Arc::strong_count(&events), 1);
}
#[tokio::test]
async fn ordinary_method_calls_keep_their_original_signatures() {
    let events = Arc::new(Mutex::new(Vec::new()));
    controller(events.clone()).open(99).await.unwrap();
    assert_eq!(*events.lock().unwrap(), ["user 99"]);
}
struct GenericController<T> {
    service: T,
}
#[bot_controller]
impl<T> GenericController<T>
where
    T: Fn() -> String + Send + Sync + 'static,
{
    #[command("/generic")]
    async fn run(&self) -> Result<()> {
        assert_eq!((self.service)(), "generic service");
        Ok(())
    }
}
#[tokio::test]
async fn generic_controllers_preserve_bounds() {
    let dispatcher = Nyagram::new(bot())
        .controller(GenericController {
            service: || "generic service".to_owned(),
        })
        .build()
        .unwrap();
    assert!(dispatcher.dispatch(message(1, "/generic")).await.unwrap());
}
#[cfg(feature = "fsm")]
#[tokio::test]
async fn controller_state_methods_use_the_same_instance() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let dispatcher = app(events.clone()).build().unwrap();
    dispatcher.dispatch(message(1, "/register")).await.unwrap();
    dispatcher.dispatch(message(2, "Alice")).await.unwrap();
    assert!(!dispatcher.dispatch(message(3, "finished")).await.unwrap());
    assert_eq!(*events.lock().unwrap(), ["registered Alice"]);
}
