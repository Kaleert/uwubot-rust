use nyagram::{
    prelude::*,
    repository::{BotStateRepository, InMemoryBotStateRepository},
};
#[tokio::test]
async fn memory_polling_repository_is_shared() {
    let repo = InMemoryBotStateRepository::default();
    assert_eq!(repo.load().await.unwrap(), None);
    repo.clone().save(42).await.unwrap();
    assert_eq!(repo.load().await.unwrap(), Some(42));
}
#[cfg(feature = "sqlite")]
#[tokio::test]
async fn database_polling_offsets_persist_and_are_isolated() {
    use nyagram::repository::DatabaseBotStateRepository;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("state.db");
    let repo = DatabaseBotStateRepository::open(&path, "first")
        .await
        .unwrap();
    repo.save(42).await.unwrap();
    drop(repo);
    let repo = DatabaseBotStateRepository::open(&path, "first")
        .await
        .unwrap();
    assert_eq!(repo.load().await.unwrap(), Some(42));
    assert_eq!(
        DatabaseBotStateRepository::open(&path, "other")
            .await
            .unwrap()
            .load()
            .await
            .unwrap(),
        None
    );
}
#[cfg(feature = "config")]
#[test]
fn configuration_validation_and_debug_do_not_leak_secrets() {
    use nyagram::config::NyagramConfig;
    let config = NyagramConfig::from_toml("token = '1:secret'\nconcurrency = 3").unwrap();
    assert!(!format!("{config:?}").contains("secret"));
    assert!(config.application().unwrap().build().is_ok());
    assert!(NyagramConfig::from_toml("token='secret'\nunknown=1").is_err());
    assert!(NyagramConfig::from_toml("token='secret'\nconcurrency=0")
        .unwrap()
        .application()
        .unwrap()
        .build()
        .is_err());
}
#[cfg(all(feature = "config", feature = "polling"))]
#[test]
fn toml_application_reports_invalid_polling_settings_before_resolving_the_token() {
    use nyagram::config::NyagramConfig;

    for (settings, field) in [
        ("batch_limit = 0", "batch_limit"),
        ("batch_limit = 101", "batch_limit"),
        ("retry_delay_seconds = 0", "retry_delay_seconds"),
        ("max_backoff_seconds = 0", "max_backoff_seconds"),
    ] {
        let config = NyagramConfig::from_toml(&format!("[polling]\n{settings}")).unwrap();
        assert!(matches!(
            config.application(),
            Err(nyagram::Error::Configuration(message)) if message.contains(field)
        ));
    }

    let config = NyagramConfig::from_toml(
        "token = '1:test'\n[polling]\ntimeout_seconds = 0\nbatch_limit = 1",
    )
    .unwrap();
    assert!(config.application().unwrap().build().is_ok());
}

#[cfg(feature = "validation")]
#[test]
fn validators_check_unicode_lengths_and_entire_patterns() {
    use nyagram::validation::Validator;
    assert!(Validator::length("Вася", 4, 4));
    assert!(Validator::matches("123", r"\d+").unwrap());
    assert!(!Validator::matches("x123", r"\d+").unwrap());
    assert!(Validator::matches("x", "(").is_err());
    assert!(!Validator::range(f64::NAN, 0., 1.));
    assert!(Validator::phone("+77012345678"));
    assert!(!Validator::phone("+0123"));
    assert!(Validator::email("a@example.org"));
    assert!(!Validator::url("file:///etc/passwd"));
}
#[cfg(feature = "full-api")]
#[test]
fn prices_check_final_total_and_overflow() {
    use nyagram::feature::payments::PriceBuilder;
    assert!(PriceBuilder::new().build().is_err());
    let prices = PriceBuilder::new()
        .add("item", 100)
        .unwrap()
        .add("discount", -20)
        .unwrap();
    assert_eq!(prices.total(), 80);
    assert_eq!(prices.build().unwrap().len(), 2);
    assert!(PriceBuilder::new()
        .add("item", i64::MAX)
        .unwrap()
        .add("more", 1)
        .is_err());
    assert!(PriceBuilder::new()
        .add("invalid", 0)
        .unwrap()
        .build()
        .is_err());
}
fn update(chat: i64, user: i64) -> Update {
    serde_json::from_value(serde_json::json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":chat,"type":"private"},"from":{"id":user,"is_bot":false,"first_name":"A"},"text":"/limited"}})).unwrap()
}
#[tokio::test]
async fn rate_scope_shares_user_across_chats_and_chat_across_users() {
    use nyagram::security::RateLimitScope;
    use std::time::Duration;
    for (scope, chat, user) in [(RateLimitScope::User, 2, 1), (RateLimitScope::Chat, 1, 2)] {
        let app = Nyagram::new(Bot::new("1:test").unwrap())
            .handler(
                Handler::command("/limited", |_| async { Ok(()) })
                    .rate_limit(1, Duration::from_secs(60))
                    .rate_scope(scope),
            )
            .build()
            .unwrap();
        app.dispatch(update(1, 1)).await.unwrap();
        assert!(matches!(
            app.dispatch(update(chat, user)).await,
            Err(Error::RateLimited)
        ));
    }
}
#[derive(Debug, thiserror::Error)]
#[error("application failure")]
struct ApplicationError;
#[tokio::test]
async fn typed_exception_advice_receives_custom_errors_without_network_calls() {
    use nyagram::{ErrorHandler, GlobalExceptionHandler};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let count = Arc::new(AtomicUsize::new(0));
    let c = count.clone();
    let advice = GlobalExceptionHandler::new().on::<ApplicationError, _, _>(move |_, _| {
        c.fetch_add(1, Ordering::SeqCst);
        async { Ok(()) }
    });
    let advice = Arc::new(advice);
    let handler = advice.clone();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command("/limited", move |ctx| {
            let handler = handler.clone();
            async move { handler.handle(ctx, &Error::custom(ApplicationError)).await }
        }))
        .build()
        .unwrap();
    app.dispatch(update(1, 1)).await.unwrap();
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
#[cfg(feature = "i18n")]
#[test]
fn duration_formatting_supports_localized_units_and_infinity() {
    use nyagram::{i18n::LocaleService, util::time_util::*};
    use std::time::Duration;
    let service = LocaleService::default();
    assert_eq!(format_duration(None, &service, "en").unwrap(), "forever");
    assert_eq!(
        format_duration(Some(Duration::from_secs(3660)), &service, "en").unwrap(),
        "1h 1m"
    );
    assert_eq!(plural_form(11), "many");
    assert_eq!(plural_form(21), "one");
    assert_eq!(plural_form(24), "few");
}
#[test]
fn widget_validation_checks_utf8_and_zlib_limits() {
    use nyagram::api::{
        methods::SendWidget, objects::EphemeralMessageParameters, validation::WidgetLimits,
        TelegramMethod,
    };
    assert!(WidgetLimits::html("").is_err());
    assert!(WidgetLimits::html(&"x".repeat(32768)).is_ok());
    assert!(WidgetLimits::html(&"x".repeat(32769)).is_err());
    assert!(WidgetLimits::utf8(Some(&"я".repeat(513)), 0, 1024, "data").is_err());
    assert!(SendWidget::new(1.into(), "html".into())
        .public_data("x".repeat(1025))
        .validate()
        .is_err());
    let ephemeral = nyagram::api::methods::SendMessage::default()
        .text("callback reply")
        .ephemeral_message_parameters(EphemeralMessageParameters::new().callback_query_id("q"));
    assert!(ephemeral.validate().is_ok());
}

#[tokio::test]
async fn stopping_a_failed_chat_action_reports_the_background_task_error() {
    use nyagram::{
        client::proxy::{ClientProvider, SelectedClient},
        feature::system::ChatActionService,
    };
    struct BrokenClient(std::sync::Arc<tokio::sync::Notify>);
    impl ClientProvider for BrokenClient {
        fn select(&self, _: &reqwest::Client) -> SelectedClient {
            self.0.notify_one();
            panic!("action client exploded")
        }
    }
    let attempted = std::sync::Arc::new(tokio::sync::Notify::new());
    let service = ChatActionService::new(
        nyagram::api::Bot::new("1:test")
            .unwrap()
            .client_provider(BrokenClient(attempted.clone())),
    );
    let guard = service.start(1, "typing");
    tokio::time::timeout(std::time::Duration::from_secs(1), attempted.notified())
        .await
        .unwrap();
    assert!(matches!(guard.stop().await, Err(nyagram::Error::Task(_))));
}
