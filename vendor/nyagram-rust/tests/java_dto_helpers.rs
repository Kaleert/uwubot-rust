use nyagram::api::{Message, User};
use nyagram::{util::text_util, InlineKeyboardBuilder};

#[test]
fn user_helpers_escape_html_and_respect_username() {
    let user: User = serde_json::from_value(serde_json::json!({
        "id": 42, "is_bot": false, "first_name": "A<&", "last_name": "B>",
        "is_premium": true
    }))
    .unwrap();
    assert_eq!(user.full_name(), "A<& B>");
    assert_eq!(user.deep_link(), "tg://user?id=42");
    assert_eq!(
        user.mention(),
        "<a href=\"tg://user?id=42\">A&lt;&amp; B&gt;</a>"
    );
    assert!(user.check_is_premium());
    let with_username: User = serde_json::from_value(serde_json::json!({
        "id": 42, "is_bot": false, "first_name": "A", "username": "test"
    }))
    .unwrap();
    assert_eq!(with_username.mention(), "@test");
    assert!(!with_username.check_is_premium());
}

#[test]
fn message_helpers_handle_entities_captions_and_media() {
    let message: Message = serde_json::from_value(serde_json::json!({
        "message_id": 7, "date": 1700000000,
        "chat": {"id": 42, "type": "private"},
        "text": "/ban @user 1d",
        "entities": [{"type":"bot_command", "offset":0, "length":4}],
        "photo": [
            {"file_id":"small","file_unique_id":"unique-small", "width":100, "height":100, "file_size":200},
            {"file_id":"large","file_unique_id":"unique-large", "width":300, "height":300, "file_size":500}
        ]
    }))
    .unwrap();
    assert!(message.is_command());
    assert_eq!(message.command(), Some("/ban"));
    assert_eq!(message.command_args(), Some("@user 1d"));
    assert_eq!(message.text_or_caption(), Some("/ban @user 1d"));
    assert_eq!(message.best_photo_id(), Some("large"));
    assert_eq!(message.primary_file_id(), Some("large"));
    assert_eq!(message.content_type(), "text");
    assert!(message.is_user_chat());

    let caption: Message = serde_json::from_value(serde_json::json!({
        "message_id": 8, "date": 1700000000,
        "chat": {"id": -2, "type": "supergroup"},
        "caption": "/send hello",
        "caption_entities": [{"type":"bot_command", "offset":0, "length":5}],
        "video": {"width":1,"height":1,"duration":0,"file_id":"video1","file_unique_id":"unique-video1"}
    }))
    .unwrap();
    assert!(caption.is_command());
    assert_eq!(caption.command_args(), Some("hello"));
    assert_eq!(caption.primary_media_type(), Some("video"));
    assert_eq!(caption.primary_file_id(), Some("video1"));
    assert!(caption.is_group_chat());
}

#[test]
fn malformed_utf16_command_entity_is_safe() {
    let message: Message = serde_json::from_value(serde_json::json!({
        "message_id": 8, "date": 1700000000,
        "chat": {"id": 2, "type": "private"},
        "text": "/🦀 hello",
        "entities": [{"type":"bot_command", "offset":0, "length":2}]
    }))
    .unwrap();
    assert!(!message.is_command()); // half of a surrogate pair is not a valid boundary
}

#[test]
fn fluent_inline_keyboard_matches_java_row_workflow() {
    let k = InlineKeyboardBuilder::create()
        .button("Yes", "yes")
        .button("No", "no")
        .end_row()
        .url("Help", "https://example.com")
        .copy_button("Copy", "NYAGRAM-2026")
        .build()
        .unwrap();
    assert_eq!(k.inline_keyboard.len(), 2);
    assert_eq!(k.inline_keyboard[0].len(), 2);
    assert_eq!(k.inline_keyboard[1].len(), 2);
    assert!(InlineKeyboardBuilder::new()
        .button("Bad", "я".repeat(33))
        .build()
        .is_err());
    assert!(InlineKeyboardBuilder::new()
        .url("Bad", "javascript:alert(1)")
        .build()
        .is_err());
    assert_eq!(text_util::code("<&>"), "<code>&lt;&amp;&gt;</code>");
}

#[cfg(feature = "full-api")]
#[test]
fn fluent_reply_keyboard_matches_java_row_workflow() {
    use nyagram::util::keyboard::ReplyKeyboardBuilder;
    let keyboard = ReplyKeyboardBuilder::create()
        .button("Yes")
        .button("No")
        .end_row()
        .button("Cancel")
        .resize(true)
        .one_time(true)
        .build()
        .unwrap();
    assert_eq!(keyboard.keyboard.len(), 2);
    assert_eq!(keyboard.keyboard[0].len(), 2);
    assert_eq!(keyboard.keyboard[1][0].text, "Cancel");
}

#[test]
fn html_help_escapes_description_aliases_and_hides_commands() {
    use nyagram::{CommandMeta, HelpGenerator};
    let command = CommandMeta {
        path: "/start".into(),
        aliases: vec!["/help<&".into()],
        description: "A <dangerous> command".into(),
        category: "General".into(),
        usage: "/start <name>".into(),
        hidden: false,
        permissions: vec![],
        level: None,
    };
    let html = HelpGenerator::format_html(&[
        command.clone(),
        CommandMeta {
            hidden: true,
            ..command
        },
    ]);
    assert!(html.contains("<b>/start</b> &lt;name&gt;"));
    assert!(!html.contains("<name>"));
    assert!(html.contains("/help&lt;&amp;"));
    assert!(html.contains("A &lt;dangerous&gt; command"));
    assert_eq!(html.matches("A &lt;dangerous&gt; command").count(), 1);
}

#[test]
fn additional_message_helpers_match_java_semantics() {
    let message: Message = serde_json::from_value(serde_json::json!({
        "message_id": 9, "date": 1700000000,
        "chat": {"id": -100123, "type": "supergroup"},
        "sender_chat": {"id": -100888, "type": "channel"},
        "caption": "hello", "caption_entities": [{"type":"bold","offset":0,"length":5}],
        "photo": [{"file_id":"pic","file_unique_id":"unique-pic", "file_size":18,"width":100,"height":100}],
        "media_group_id": "album1", "forward_origin":{"type":"channel","date":1,"chat":{"id":-100888,"type":"channel"},"message_id":1},
        "has_protected_content": true
    }))
    .unwrap();
    assert_eq!(message.chat_id(), -100123);
    assert_eq!(message.from_id(), None);
    assert_eq!(message.sender_chat_id(), Some(-100888));
    assert!(message.is_anonymous());
    assert!(message.has_caption_entities());
    assert!(!message.has_entities());
    assert_eq!(message.entities_or_caption_entities().len(), 1);
    assert!(message.is_forward());
    assert!(message.is_media_message());
    assert!(message.has_photo());
    assert!(message.has_media_group());
    assert!(message.is_part_of_album());
    assert!(!message.can_be_deleted());
    assert!(!message.can_be_edited());
    assert!(!message.check_is_automatic_forward());
    assert!(!message.is_group_migration_message());
}

#[test]
fn empty_entities_and_album_ids_are_not_present() {
    let message: Message = serde_json::from_value(serde_json::json!({
        "message_id": 10, "date": 1700000000,
        "chat": {"id": 3, "type": "private"}, "text":"hi",
        "entities": [], "caption_entities": [], "media_group_id":"",
        "is_automatic_forward": null, "has_protected_content": null
    }))
    .unwrap();
    assert!(message.entities_or_caption_entities().is_empty());
    assert!(!message.has_entities());
    assert!(!message.has_media_group());
    assert!(!message.is_part_of_album());
    assert!(!message.is_anonymous());
    assert!(!message.check_has_protected_content());
}

#[test]
fn public_typed_dto_helpers_handle_literal_true_flags() {
    use nyagram::api::{
        objects::{Chat, User},
        True,
    };
    let user = User::new(42, false, "User".into());
    assert!(!user.check_is_bot());
    assert!(!user.check_is_premium());
    assert!(user.is_premium(True).check_is_premium());
    let chat = Chat::new(42, "private".into());
    assert!(!chat.is_direct_messages_chat());
    assert!(chat.is_direct_messages(True).is_direct_messages_chat());
}
