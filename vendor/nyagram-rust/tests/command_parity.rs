#![cfg(feature = "macros")]
use nyagram::{prelude::*, ExecutionMode};
use serde_json::json;
use std::sync::{Arc, Mutex};
struct Settings(Arc<Mutex<Vec<String>>>);
#[bot_controller("/settings")]
impl Settings {
    #[command("", description = "Root")]
    async fn root(&self) -> Result<()> {
        self.0.lock().unwrap().push("root".into());
        Ok(())
    }
    #[command("audio",aliases=["sound"],category="Settings")]
    async fn audio(&self, #[arg] volume: u8) -> Result<()> {
        self.0.lock().unwrap().push(format!("volume={volume}"));
        Ok(())
    }
}
fn message(chat: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":chat,"message":{"message_id":1,"date":1,"chat":{"id":chat,"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"A"},"text":text}})).unwrap()
}
#[tokio::test]
async fn controller_prefix_supports_root_subcommands_and_aliases() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .controller(Settings(log.clone()))
        .build()
        .unwrap();
    app.dispatch(message(1, "/settings")).await.unwrap();
    app.dispatch(message(1, "/settings sound 42"))
        .await
        .unwrap();
    assert_eq!(*log.lock().unwrap(), ["root", "volume=42"]);
}
#[command("Меню",aliases=["menu"],description="Text trigger")]
async fn text_menu(ctx: Context, #[arg] name: String) -> Result<()> {
    assert_eq!(name, "Вася");
    assert_eq!(ctx.command_meta().unwrap().path, "Меню");
    Ok(())
}
#[tokio::test]
async fn unicode_text_triggers_and_aliases_parse_arguments() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .command(text_menu)
        .build()
        .unwrap();
    assert!(app.dispatch(message(1, "Меню Вася")).await.unwrap());
    assert!(app.dispatch(message(1, "menu Вася")).await.unwrap());
    assert!(!app.dispatch(message(1, "Менюша Вася")).await.unwrap());
}
#[tokio::test]
async fn concurrent_commands_bypass_same_user_serialization() {
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(
            Handler::command("/parallel", move |_| {
                let barrier = barrier.clone();
                async move {
                    barrier.wait().await;
                    Ok(())
                }
            })
            .execution(ExecutionMode::Concurrent),
        )
        .build()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        let (a, b) = tokio::join!(
            app.dispatch(message(1, "/parallel")),
            app.dispatch(message(2, "/parallel"))
        );
        assert!(a.unwrap());
        assert!(b.unwrap());
    })
    .await
    .unwrap();
}
#[derive(Debug, PartialEq, nyagram::FromArgument)]
enum Mode {
    Fast,
    #[argument(rename = "slow-mode")]
    Slow,
}
#[test]
fn enum_and_composite_duration_arguments_match_java_concepts() {
    use nyagram::{Arguments, FromArgument};
    use std::time::Duration;
    assert_eq!(Mode::from_argument("FAST").unwrap(), Mode::Fast);
    assert_eq!(Mode::from_argument("slow-mode").unwrap(), Mode::Slow);
    assert!(Mode::from_argument("unknown").is_err());
    assert_eq!(
        Duration::from_argument("1d2h 30m").unwrap(),
        Duration::from_secs(95400)
    );
    assert!(Duration::from_argument("1hgarbage").is_err());
    assert!(Duration::from_argument("0s").is_err());
    let mut args = Arguments::new(vec!["навсегда".into()]);
    assert_eq!(args.optional::<Duration>().unwrap(), None);
    args.finish().unwrap();
}
#[cfg(feature = "fsm")]
struct DataController;
#[cfg(feature = "fsm")]
#[bot_controller]
impl DataController {
    #[command("/save")]
    async fn save(&self, ctx: Context) -> Result<()> {
        ctx.session::<()>()?.set_data("name", "Alice").await
    }
    #[command("/load")]
    async fn load(
        &self,
        #[session_data("name")] name: String,
        #[session_data("missing")] missing: Option<String>,
    ) -> Result<()> {
        assert_eq!(name, "Alice");
        assert!(missing.is_none());
        Ok(())
    }
}
#[cfg(feature = "fsm")]
#[tokio::test]
async fn session_data_is_injected_from_the_current_session() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .controller(DataController)
        .build()
        .unwrap();
    app.dispatch(message(1, "/save")).await.unwrap();
    app.dispatch(message(1, "/load")).await.unwrap();
}
#[command("/void")]
async fn void_handler() {}
#[command("/result")]
async fn result_handler() -> nyagram::CommandResult {
    nyagram::CommandResult::NoResponse
}
#[tokio::test]
async fn void_and_declarative_outputs_are_supported() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .command(void_handler)
        .command(result_handler)
        .build()
        .unwrap();
    assert!(app.dispatch(message(1, "/void")).await.unwrap());
    assert!(app.dispatch(message(1, "/result")).await.unwrap());
}
#[callback("open_{id}/name={name}")]
async fn embedded_callback(#[var] id: i64, #[var] name: String) -> Result<()> {
    assert_eq!(id, 42);
    assert_eq!(name, "Иван:Иванов");
    Ok(())
}
#[tokio::test]
async fn callback_variables_support_embedded_names_and_delimiters() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .callback(embedded_callback)
        .build()
        .unwrap();
    let update=serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":1,"is_bot":false,"first_name":"A"},"data":"open_42/name=Иван:Иванов"}})).unwrap();
    assert!(app.dispatch(update).await.unwrap());
}
#[tokio::test]
async fn commands_and_text_triggers_match_case_without_changing_argument_case() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .command(text_menu)
        .build()
        .unwrap();
    assert!(app.dispatch(message(1, "  меню Вася")).await.unwrap());
}
struct MissingService;
#[command("/identity")]
async fn injected_identity(
    user: nyagram::api::User,
    message: nyagram::api::Message,
    update: Arc<Update>,
    optional: Option<State<MissingService>>,
) {
    assert_eq!(user.id, 1);
    assert_eq!(message.text.as_deref(), Some("/identity"));
    assert_eq!(update.update_id, 1);
    assert!(optional.is_none());
}
#[tokio::test]
async fn standard_context_values_and_optional_services_are_injected() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .command(injected_identity)
        .build()
        .unwrap();
    assert!(app.dispatch(message(1, "/identity")).await.unwrap());
}
struct RawProcessor;
impl nyagram::bot::processor::CommandProcessor for RawProcessor {
    type Method = SendMessage;
    fn process(&self, ctx: Context) -> nyagram::BoxFuture<Result<Option<Self::Method>>> {
        Box::pin(async move {
            assert_eq!(ctx.text(), Some("unmatched"));
            Ok(None)
        })
    }
}
#[tokio::test]
async fn custom_processor_handles_unmatched_updates_without_an_outgoing_method() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .processor(RawProcessor)
        .build()
        .unwrap();
    assert!(app.dispatch(message(1, "unmatched")).await.unwrap());
}
