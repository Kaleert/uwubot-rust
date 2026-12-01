use nyagram::util::keyboard::InlineKeyboardBuilder;
use nyagram::{api::objects, event::EventType, prelude::*, FromContext};
use serde_json::json;

#[cfg(feature = "macros")]
#[command("/canonical")]
async fn canonical_handler(message: objects::Message, user: objects::User) -> Result<()> {
    assert_eq!(message.effect_id.as_deref(), Some("effect"));
    assert_eq!(user.id, 5);
    Ok(())
}

#[cfg(feature = "macros")]
#[tokio::test]
async fn macro_handlers_accept_public_dtos_directly() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .command(canonical_handler)
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({"update_id":1,"message":{
        "message_id":2,"date":1,"chat":{"id":3,"type":"private"},
        "from":{"id":5,"is_bot":false,"first_name":"A"},
        "text":"/canonical","effect_id":"effect"}}))
    .unwrap();
    assert!(app.dispatch(update).await.unwrap());
}

#[test]
fn nested_and_non_message_unknown_fields_survive_roundtrip() {
    for payload in [
        json!({"update_id":1,"future_update":{"value":1},"message":{
            "message_id":2,"date":1,"chat":{"id":3,"type":"private","future_chat":4},
            "from":{"id":5,"is_bot":false,"first_name":"A","future_user":6},
            "photo":[{"file_id":"f","file_unique_id":"u","width":1,"height":2,"future_photo":7}],
            "future_message":8}}),
        json!({"update_id":2,"inline_query":{"id":"q","from":{"id":5,"is_bot":false,"first_name":"A"},
            "query":"test","offset":"","future_query":{"field":true}}}),
    ] {
        let update: objects::Update = serde_json::from_value(payload.clone()).unwrap();
        assert_eq!(serde_json::to_value(&update).unwrap(), payload);
        let event: serde_json::Value = update.event_data().unwrap();
        assert!(event.get("future_message").is_some() || event.get("future_query").is_some());
    }
}

#[tokio::test]
async fn full_message_extractors_and_borrowed_context_preserve_fields() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command("/inspect", |ctx| async move {
            let borrowed: &objects::Message = ctx.message().unwrap();
            assert_eq!(borrowed.effect_id.as_deref(), Some("effect"));
            assert!(std::ptr::eq(
                borrowed,
                ctx.update.message.as_deref().unwrap()
            ));
            let message = objects::Message::from_context(ctx.clone()).await?;
            let user = objects::User::from_context(ctx.clone()).await?;
            let update = objects::Update::from_context(ctx).await?;
            assert_eq!(message.extra["future"], 9);
            assert_eq!(user.language_code.as_deref(), Some("ru"));
            assert_eq!(update.message.unwrap().effect_id, message.effect_id);
            Ok(())
        }))
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({"update_id":1,"message":{
        "message_id":2,"date":1,"chat":{"id":3,"type":"private"},
        "from":{"id":5,"is_bot":false,"first_name":"A","language_code":"ru"},
        "text":"/inspect","effect_id":"effect","future":9}}))
    .unwrap();
    assert!(app.dispatch(update).await.unwrap());
}

#[tokio::test]
async fn inaccessible_callback_keeps_chat_without_exposing_editable_message() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::callback("inspect", |ctx| async move {
            assert_eq!(ctx.chat_id()?, 3);
            assert_eq!(ctx.user_id()?, 5);
            assert!(ctx.message().is_none());
            assert!(matches!(
                ctx.edit("text").await,
                Err(Error::MissingContext("accessible message"))
            ));
            assert!(Option::<objects::Message>::from_context(ctx)
                .await?
                .is_none());
            Ok(())
        }))
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({"update_id":1,"callback_query":{
        "id":"q","chat_instance":"c","data":"inspect",
        "from":{"id":5,"is_bot":false,"first_name":"A"},
        "message":{"message_id":2,"date":0,"chat":{"id":3,"type":"private"}}}}))
    .unwrap();
    assert!(app.dispatch(update).await.unwrap());
}

#[tokio::test]
async fn reaction_event_context_uses_typed_user_and_chat() {
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::event(
            EventType::MessageReaction,
            |ctx| async move {
                assert_eq!(ctx.chat_id()?, 3);
                assert_eq!(ctx.user_id()?, 5);
                let reaction: objects::MessageReactionUpdated = ctx.event_data()?;
                assert_eq!(reaction.message_id, 2);
                assert_eq!(reaction.extra["future"], true);
                Ok(())
            },
        ))
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({"update_id":1,"message_reaction":{
        "chat":{"id":3,"type":"private"},"message_id":2,"date":1,
        "user":{"id":5,"is_bot":false,"first_name":"A"},
        "old_reaction":[],"new_reaction":[],"future":true}}))
    .unwrap();
    assert!(app.dispatch(update).await.unwrap());
}

#[test]
fn keyboard_builder_accepts_full_api_actions_and_rejects_conflicts() {
    let keyboard = InlineKeyboardBuilder::new()
        .add(
            objects::InlineKeyboardButton::new("Open".to_owned())
                .web_app(objects::WebAppInfo::new("https://example.com".to_owned())),
        )
        .add(objects::InlineKeyboardButton::new("Search".to_owned()).switch_inline_query(""))
        .build()
        .unwrap();
    assert!(keyboard.inline_keyboard[0][0].web_app.is_some());
    assert!(InlineKeyboardBuilder::new()
        .add(objects::InlineKeyboardButton::callback("Conflict", "data").switch_inline_query(""))
        .build()
        .is_err());
}
