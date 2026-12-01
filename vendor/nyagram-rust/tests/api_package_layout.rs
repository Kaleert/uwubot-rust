//! Compile-time smoke test for Java-style category paths and legacy flat exports.
use nyagram::api::{methods, objects};

#[test]
fn categorized_and_flat_api_reexports_resolve() {
    // The modules below are compile-time assertions: rustc will fail this test
    // if the category structure or flat public aliases break.
    let message = std::any::type_name::<objects::message::Message>();
    assert_eq!(message, std::any::type_name::<objects::Message>());
    let user = std::any::type_name::<objects::users::User>();
    assert_eq!(user, std::any::type_name::<objects::User>());
    let send = std::any::type_name::<methods::send::SendMessage>();
    assert_eq!(send, std::any::type_name::<methods::SendMessage>());
    let callback = std::any::type_name::<methods::callback::AnswerCallbackQuery>();
    assert_eq!(
        callback,
        std::any::type_name::<methods::AnswerCallbackQuery>()
    );
    let sticker = std::any::type_name::<methods::stickers::AddStickerToSet>();
    assert_eq!(sticker, std::any::type_name::<methods::AddStickerToSet>());
    let result = std::any::type_name::<objects::inlinequery::result::InlineQueryResultArticle>();
    assert_eq!(
        result,
        std::any::type_name::<objects::InlineQueryResultArticle>()
    );
}

#[test]
fn context_and_client_share_the_public_dto_types() {
    fn identity<T: 'static, U: 'static>() {
        assert_eq!(std::any::TypeId::of::<T>(), std::any::TypeId::of::<U>());
    }
    identity::<nyagram::api::Message, objects::Message>();
    identity::<nyagram::api::User, objects::User>();
    identity::<nyagram::api::Chat, objects::Chat>();
    identity::<nyagram::api::Update, objects::Update>();
    identity::<nyagram::api::CallbackQuery, objects::CallbackQuery>();
    identity::<nyagram::api::InlineKeyboardButton, objects::InlineKeyboardButton>();
    identity::<nyagram::api::InlineKeyboardMarkup, objects::InlineKeyboardMarkup>();
    identity::<nyagram::api::WebhookInfo, objects::WebhookInfo>();
    identity::<nyagram::api::ResponseParameters, objects::ResponseParameters>();
    fn extractor<T: nyagram::FromContext>() {}
    extractor::<objects::Message>();
    extractor::<objects::User>();
    extractor::<objects::Update>();
}
