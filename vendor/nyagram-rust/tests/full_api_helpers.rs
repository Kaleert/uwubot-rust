#![cfg(feature = "full-api")]

use nyagram::api::objects::{Chat, Message, MessageEntity, User};
use serde_json::json;

#[test]
fn full_user_and_chat_helpers_preserve_serialized_fields() {
    let user: User = serde_json::from_value(json!({
        "id": 42, "is_bot": false, "first_name": "Alice", "last_name": "Smith",
        "username": "alice", "is_premium": true
    }))
    .unwrap();
    assert_eq!(user.full_name(), "Alice Smith");
    assert_eq!(user.mention(), "@alice");
    assert_eq!(user.deep_link(), "tg://user?id=42");
    assert!(user.check_is_premium());

    let chat: Chat = serde_json::from_value(json!({
        "id": -100, "type": "supergroup", "title": "Community"
    }))
    .unwrap();
    assert!(chat.is_group());
    assert!(chat.is_super_group_chat());
    assert!(!chat.is_private());
    assert_eq!(chat.display_name(), "Community");
}

#[test]
fn commands_use_telegram_utf16_entity_offsets() {
    let message: Message = serde_json::from_value(json!({
        "message_id": 3, "date": 1, "chat": {"id": 42, "type": "private"},
        "text": "/start 😀 hello",
        "entities": [{"type":"bot_command", "offset":0, "length":6}]
    }))
    .unwrap();
    assert_eq!(message.command(), Some("/start"));
    assert_eq!(message.command_args(), Some("😀 hello"));

    let emoji_entity = MessageEntity::new("bold".into(), 7, 2);
    assert_eq!(emoji_entity.extract_text("/start 😀 hello"), Some("😀"));
    let invalid_mid_surrogate = MessageEntity::new("bold".into(), 8, 1);
    assert_eq!(invalid_mid_surrogate.extract_text("/start 😀 hello"), None);
}

#[test]
fn media_and_message_helpers_keep_narrow_semantics() {
    let message: Message = serde_json::from_value(json!({
        "message_id": 7, "date": 1, "chat": {"id":1, "type":"private"},
        "caption": "picture", "media_group_id": "",
        "photo": [
            {"file_id":"small", "file_unique_id":"s", "width":10, "height":10, "file_size":120},
            {"file_id":"large", "file_unique_id":"l", "width":80, "height":80, "file_size":420}
        ]
    }))
    .unwrap();
    assert_eq!(message.text_or_caption(), Some("picture"));
    assert_eq!(message.best_photo_id(), Some("large"));
    assert!(message.has_media());
    assert!(!message.is_part_of_album());
    assert!(!message.is_forward());
}

#[test]
fn java_chat_group_and_supergroup_semantics() {
    let simple: Chat = serde_json::from_value(json!({"id":-1,"type":"group"})).unwrap();
    let supergroup: Chat = serde_json::from_value(json!({"id":-2,"type":"supergroup"})).unwrap();
    assert!(simple.is_group_chat());
    assert!(!supergroup.is_group_chat());
    assert!(supergroup.is_group());
    assert!(supergroup.is_supergroup_chat());
}

#[test]
fn java_message_service_and_media_semantics() {
    let service: Message = serde_json::from_value(json!({
        "message_id":1,"date":1,"chat":{"id":1,"type":"group"},
        "new_chat_title":"New name"}))
    .unwrap();
    assert!(service.is_service_message());
    assert!(!service.can_be_deleted());
    assert_eq!(service.content_type(), "service");
    let picture: Message = serde_json::from_value(json!({
        "message_id":2,"date":1,"chat":{"id":1,"type":"private"},
        "photo":[{"file_id":"p","file_unique_id":"u","width":50,"height":60}]
    }))
    .unwrap();
    assert_eq!(picture.primary_media_type(), Some("photo"));
    assert_eq!(picture.primary_file_id(), Some("p"));
}
