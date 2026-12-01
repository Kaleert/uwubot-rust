# Java parity — batch 02: Message convenience helpers

Reference: Kaleert/Nyagram, Java `api/objects/message/Message.java` at commit `14dff43029f8f1f4b94d6d798f0021bec3765ba5`.

This small batch augments Rust's lightweight `api::Message`, without modifying generated Bot API source files or the core dispatcher.

Added helpers:

- IDs: `chat_id`, `from_id`, `sender_chat_id`.
- Entities: `has_entities`, `has_caption_entities`, `entities_or_caption_entities`.
- Flags: `is_forward`, `is_automatic_forward`, `has_protected_content`, `is_anonymous`, `is_group_migration_message`.
- Media: `is_media_message`, `has_photo`, `has_video`, `has_document`, `has_audio`, `has_voice`, `has_sticker`, `has_animation`, `has_location`, `has_venue`, `has_reply_markup`, `has_media_group`.
- `is_part_of_album` now checks for a nonempty album ID.

The existing `can_be_edited()` is a local heuristic, **not** Telegram permission validation (chat permissions, authorship, time limits, and Bot API conditions still apply).

Tests were added to `tests/java_dto_helpers.rs` for these behaviors. They must be executed with `cargo test --test java_dto_helpers`; they were not run in the editing environment because Rust tooling is missing.

Remaining parity work: rich `Message` DTO helpers, stronger typing beyond `extra`, controller/service error handling and an integration test using an actual migrated example bot.
