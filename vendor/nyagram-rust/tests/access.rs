#![cfg(feature = "macros")]
use nyagram::prelude::*;
use serde_json::json;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Snapshot(Arc<Mutex<(Vec<String>, String)>>);
#[command("/help", description = "Справка")]
async fn help(ctx: Context, snapshot: State<Snapshot>) -> Result<()> {
    let paths = ctx
        .available_commands()
        .await?
        .into_iter()
        .map(|m| m.path)
        .collect();
    let text = ctx.help_text().await?;
    *snapshot.0 .0.lock().unwrap() = (paths, text);
    Ok(())
}
#[command("/alpha", aliases = ["/a"], description = "Открытая команда")]
async fn alpha() -> Result<()> {
    Ok(())
}
#[command("/hidden", hidden = true, description = "Скрытая команда")]
async fn hidden() -> Result<()> {
    Ok(())
}
#[command("/admin", description = "Права администратора")]
#[permission("admin")]
async fn admin() -> Result<()> {
    Ok(())
}
#[command("/moderator", description = "Диапазон уровней")]
#[level(min = 10, max = 20)]
async fn moderator() -> Result<()> {
    Ok(())
}
#[command("/newbie", description = "Для новичков")]
#[level(max = 5)]
async fn newbie() -> Result<()> {
    Ok(())
}
#[command("/undescribed")]
async fn undescribed() -> Result<()> {
    Ok(())
}
fn bot() -> Bot {
    Bot::new("1:test").unwrap()
}
fn update(user: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":99,"type":"private"},"from":{"id":user,"is_bot":false,"first_name":"Test"},"text":text}})).unwrap()
}
fn app(snapshot: Snapshot) -> Nyagram {
    Nyagram::new(bot())
        .state(snapshot)
        .command(help)
        .command(alpha)
        .command(hidden)
        .command(admin)
        .command(moderator)
        .command(newbie)
        .command(undescribed)
        .permission_checker(|ctx, permission| async move {
            Ok(ctx.user_id()? == 10 && permission == "admin")
        })
        .level_provider(|ctx| async move { Ok(ctx.user_id()? as i32) })
}
#[tokio::test]
async fn help_filters_permissions_levels_hidden_and_undescribed_commands() {
    let snapshot = Snapshot::default();
    let dispatcher = app(snapshot.clone()).build().unwrap();
    for (user, expected) in [
        (1, vec!["/alpha", "/help", "/newbie"]),
        (10, vec!["/admin", "/alpha", "/help", "/moderator"]),
        (21, vec!["/alpha", "/help"]),
    ] {
        dispatcher.dispatch(update(user, "/help")).await.unwrap();
        let output = snapshot.0.lock().unwrap();
        assert_eq!(output.0, expected);
        assert!(output.1.contains("/alpha (/a)"));
        assert!(!output.1.contains("/hidden"));
        assert!(!output.1.contains("/undescribed"));
    }
    // Hidden affects help visibility, not direct invocation.
    assert!(dispatcher.dispatch(update(1, "/hidden")).await.unwrap());
}
#[tokio::test]
async fn dispatch_enforces_the_same_access_policy_as_help() {
    let dispatcher = app(Snapshot::default()).build().unwrap();
    assert!(matches!(
        dispatcher.dispatch(update(1, "/admin")).await,
        Err(Error::PermissionDenied(_))
    ));
    assert!(matches!(
        dispatcher.dispatch(update(1, "/moderator")).await,
        Err(Error::LevelDenied)
    ));
    assert!(matches!(
        dispatcher.dispatch(update(21, "/moderator")).await,
        Err(Error::LevelDenied)
    ));
    assert!(dispatcher.dispatch(update(10, "/moderator")).await.unwrap());
    assert!(dispatcher.dispatch(update(20, "/moderator")).await.unwrap());
    assert!(matches!(
        dispatcher.dispatch(update(10, "/newbie")).await,
        Err(Error::LevelDenied)
    ));
}
#[test]
fn level_handlers_fail_closed_without_providers_and_reject_invalid_ranges() {
    assert!(Nyagram::new(bot()).command(moderator).build().is_err());
    assert!(Nyagram::new(bot())
        .handler(Handler::command("/invalid", |_| async { Ok(()) }).level(10, 5))
        .level_provider(|_| async { Ok(10) })
        .build()
        .is_err());
}
struct UserId(i64);
impl FromContext for UserId {
    fn from_context(ctx: Context) -> nyagram::BoxFuture<Result<Self>> {
        Box::pin(async move {
            tokio::task::yield_now().await;
            Ok(Self(ctx.user_id()?))
        })
    }
}
#[command("/custom")]
async fn custom(user: UserId, #[arg] number: i64) -> Result<()> {
    assert_eq!(user.0, number);
    Ok(())
}
#[tokio::test]
async fn custom_async_extractors_work_without_consuming_arguments() {
    assert_eq!(custom().usage.as_deref(), Some("/custom <number>"));
    let dispatcher = Nyagram::new(bot()).command(custom).build().unwrap();
    assert!(dispatcher.dispatch(update(42, "/custom 42")).await.unwrap());
}
#[tokio::test]
async fn help_provider_errors_are_not_treated_as_permission_denials() {
    let dispatcher = Nyagram::new(bot())
        .state(Snapshot::default())
        .command(help)
        .command(admin)
        .permission_checker(|_, _| async { Err(Error::MissingState("authorization backend")) })
        .build()
        .unwrap();
    assert!(matches!(
        dispatcher.dispatch(update(1, "/help")).await,
        Err(Error::MissingState(_))
    ));
}
#[test]
fn help_pages_preserve_unicode_and_stay_below_message_limits() {
    let text = "Привет 🦀\n".repeat(1200);
    let pages = nyagram::HelpGenerator::pages(&text);
    assert!(pages.len() > 1);
    assert!(pages.iter().all(|p| p.encode_utf16().count() <= 3500));
    assert_eq!(pages.concat(), text);
}
#[test]
fn keyboard_builder_checks_callback_byte_lengths_and_empty_rows() {
    use nyagram::InlineKeyboardBuilder;
    let keyboard = InlineKeyboardBuilder::new()
        .row([InlineKeyboardButton::callback("ok", "я".repeat(32))])
        .build()
        .unwrap();
    assert_eq!(
        keyboard.inline_keyboard[0][0]
            .callback_data
            .as_ref()
            .unwrap()
            .len(),
        64
    );
    assert!(InlineKeyboardBuilder::new()
        .row([InlineKeyboardButton::callback("bad", "я".repeat(33))])
        .build()
        .is_err());
    assert!(InlineKeyboardBuilder::new().row([]).build().is_err());
}
