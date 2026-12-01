use nyagram::{
    api::{methods, objects::*, TelegramMethod, True},
    util::pagination::Paginator,
};
use serde_json::json;

#[test]
fn media_helpers_handle_empty_photos_and_metadata() {
    let document = Document::new("f".into(), "u".into()).file_name("a.zip");
    assert!(document.is_archive());
    assert!(!document.is_pdf());
    assert!(document.clone().mime_type("application/pdf").is_pdf());
    assert!(document.mime_type("image/png").is_image());
    let audio = Audio::new("f".into(), "u".into(), 125)
        .performer("Artist")
        .title("Title")
        .file_name("SONG.MP3");
    assert_eq!(audio.display_name(), "Artist - Title");
    assert!(audio.is_mp3());
    assert_eq!(audio.formatted_duration(), "2:05");
    let video = Video::new("f".into(), "u".into(), 1080, 1920, 1);
    assert!(video.is_vertical());
    assert!(!video.is_horizontal());
    assert!(!video.is_square());
    assert!((video.aspect_ratio() - 0.5625).abs() < 1e-9);
    assert_eq!(video.height(0).aspect_ratio(), 0.0);
    let message = Message::new(1, 1, Chat::new(1, "private".into())).photo(vec![]);
    assert!(!message.has_media());
    assert_eq!(message.content_type(), "unknown");
}

#[test]
fn dice_jackpots_match_each_telegram_game() {
    for (emoji, max) in [
        ("🎰", 64),
        ("🎲", 6),
        ("🎯", 6),
        ("🎳", 6),
        ("🏀", 5),
        ("⚽", 5),
    ] {
        assert!(Dice::new(emoji.into(), max).is_jackpot());
        let low = Dice::new(emoji.into(), 1);
        assert!(low.is_min());
        assert!(!low.is_jackpot());
    }
    assert!(!Dice::new("?".into(), 6).is_jackpot());
}

#[test]
fn location_distance_is_stable_at_identical_and_antipodal_points() {
    let origin = Location::new(0.0, 0.0);
    assert_eq!(origin.distance_to(&origin), 0.0);
    assert!((origin.distance_to(&Location::new(0.0, 180.0)) - 20015.086796).abs() < 0.001);
    assert!(
        (Location::new(51.5074, -0.1278).distance_to(&Location::new(48.8566, 2.3522)) - 343.556)
            .abs()
            < 0.01
    );
}

#[test]
fn contact_and_business_links_preserve_names_and_encode_addresses() {
    let contact = Contact::new("123".into(), "Name".into()).last_name(" ");
    assert_eq!(contact.full_name(), "Name");
    assert!(!contact.is_associated_with_user());
    assert_eq!(contact.telegram_link(), None);
    assert_eq!(
        contact.user_id(7).telegram_link().as_deref(),
        Some("tg://user?id=7")
    );
    let venue = Venue::new(Location::new(1.25, -2.5), "Place".into(), "Address".into());
    assert_eq!(
        venue.google_maps_link(),
        "https://www.google.com/maps/search/?api=1&query=1.250000,-2.500000"
    );
    let location = BusinessLocation::new("A & B #1".into());
    let url = reqwest::Url::parse(&location.google_maps_link().unwrap()).unwrap();
    assert_eq!(
        url.query_pairs().find(|(k, _)| k == "query").unwrap().1,
        "A & B #1"
    );
    assert!(!location.has_geo_location());
}

#[test]
fn expiry_helpers_observe_strict_boundaries() {
    let invite = ChatInviteLink::new(
        "link".into(),
        User::new(1, false, "A".into()),
        false,
        false,
        false,
    )
    .expire_date(100)
    .member_limit(1);
    assert!(!invite.is_expired_at(100));
    assert!(invite.is_expired_at(101));
    assert!(invite.has_limit());
    let info = ChatFullInfo::new(1, "private".into(), 1, 1, AcceptedGiftTypes::default())
        .emoji_status_expiration_date(100);
    assert!(!info.is_emoji_status_expired_at(100));
    assert!(info.is_emoji_status_expired_at(101));
}

#[test]
fn business_hours_use_the_named_time_zone_and_dst() {
    // Monday 09:00–10:00 local. New York has different UTC offsets in winter and summer.
    let hours = BusinessOpeningHours::new(
        "America/New_York".into(),
        vec![BusinessOpeningHoursInterval::new(540, 600)],
    );
    let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap().as_second();
    assert!(hours.is_open_at(at("2026-01-05T14:00:00Z")).unwrap());
    assert!(!hours.is_open_at(at("2026-01-05T15:00:00Z")).unwrap());
    assert!(hours.is_open_at(at("2026-07-06T13:00:00Z")).unwrap());
    assert!(!hours.is_open_at(at("2026-07-06T12:59:59Z")).unwrap());
    assert_eq!(hours.opening_hours[0].duration_minutes(), 60);
    assert!(hours.time_zone_name("Missing/Zone").is_open_at(0).is_err());
}

#[test]
fn polls_preserve_tie_order_and_current_plural_correct_answers() {
    let poll = Poll::default()
        .kind("quiz")
        .options(vec![
            PollOption::new("a".into(), "A".into(), 2),
            PollOption::new("b".into(), "B".into(), 2),
            PollOption::new("c".into(), "C".into(), 1),
        ])
        .correct_option_ids(vec![1, 2, -1, 99]);
    assert_eq!(poll.winning_option().unwrap().text, "A");
    assert_eq!(poll.correct_option().unwrap().text, "B");
    assert_eq!(
        poll.correct_options()
            .map(|v| v.text.as_str())
            .collect::<Vec<_>>(),
        ["B", "C"]
    );
    assert!(poll.kind("regular").correct_option().is_none());
}

#[test]
fn chat_info_permission_defaults_do_not_turn_missing_flags_into_grants() {
    let info = ChatFullInfo::new(1, "private".into(), 1, 1, AcceptedGiftTypes::default())
        .first_name("A<&");
    assert!(info.can_send_messages());
    assert!(info.html_link().contains("A&lt;&amp;"));
    let muted = info.clone().permissions(ChatPermissions::mute_all());
    assert!(!muted.can_send_messages());
    assert!(!muted.can_send_media_messages());
    let text = info.permissions(ChatPermissions::text_only());
    assert!(text.can_send_messages());
    assert!(!text.can_send_media_messages());
    assert!(
        !ChatFullInfo::new(1, "group".into(), 1, 1, AcceptedGiftTypes::default())
            .permissions(ChatPermissions::new())
            .can_send_messages()
    );
    assert!(ChatPermissions::full().can_send_media_messages());
}

#[test]
fn anonymous_private_sender_is_synthesized_but_regular_users_are_borrowed() {
    let msg = Message::new(1, 1, Chat::new(2, "private".into()))
        .sender_chat(Chat::new(7, "private".into()).first_name("A"));
    assert_eq!(msg.effective_sender().unwrap().id, 7);
    assert!(msg.sender_mention().contains("tg://user?id=7"));
    let msg = msg.from(User::new(8, false, "B".into()));
    assert!(matches!(
        msg.effective_sender(),
        Some(std::borrow::Cow::Borrowed(_))
    ));
    assert_eq!(msg.sender_display_name(), "B");
}

#[test]
fn empty_paginators_match_java_without_invoking_mappers() {
    let paginator = Paginator::<i32>::new(vec![], 10, "p")
        .unwrap()
        .header("Header")
        .footer("Footer");
    for result in [
        paginator.build(99, |_| panic!("empty mapper")),
        paginator.buttons(0, |_| panic!("empty mapper")),
    ] {
        assert_eq!(result.text, "Список пуст");
        assert!(result.keyboard.inline_keyboard.is_empty());
        assert_eq!(result.page, 1);
    }
}

#[test]
fn business_connection_exposes_chat_id_without_inventing_a_chat() {
    let update:Update=serde_json::from_value(json!({"update_id":1,"business_connection":{"id":"c","user":{"id":7,"is_bot":false,"first_name":"A"},"user_chat_id":9,"date":1,"is_enabled":true}})).unwrap();
    assert_eq!(update.chat_id(), Some(9));
    assert!(update.event_chat().is_none());
    assert_eq!(update.from_id(), Some(7));
    assert!(update.is_business_connection());
    assert_eq!(update.update_type(), "business_connection");
}

#[test]
fn payments_keep_integer_amounts_and_expose_java_convenience_helpers() {
    let invoice = Invoice::new(
        "Title".into(),
        "Description".into(),
        "p".into(),
        "USD".into(),
        123,
    );
    assert!((invoice.real_amount() - 1.23).abs() < 1e-9);
    assert!(!invoice.is_stars());
    assert!(invoice.currency("XTR").is_stars());
    assert!(ResponseParameters::new().retry_after(1).is_rate_limit());
    assert!(ResponseParameters::new()
        .migrate_to_chat_id(-1)
        .is_migration());
}

#[test]
fn convenience_keyboards_and_content_preserve_payloads() {
    let rows = InlineKeyboardMarkup::create_vertical([
        InlineKeyboardButton::callback("A", "a"),
        InlineKeyboardButton::callback("B", "b"),
    ]);
    assert_eq!(rows.inline_keyboard.len(), 2);
    assert_eq!(
        ReplyKeyboardMarkup::simple(true, ["A", "B"]).keyboard[0].len(),
        2
    );
    assert_eq!(
        ReplyKeyboardMarkup::vertical(true, ["A", "B"])
            .keyboard
            .len(),
        2
    );
    assert_eq!(
        serde_json::to_value(ReplyKeyboardRemove::all()).unwrap(),
        json!({"remove_keyboard":true,"selective":false})
    );
    assert_eq!(
        InputTextMessageContent::html("Hi").parse_mode.as_deref(),
        Some("HTML")
    );
    let quote = TextQuote::new("Hi".into(), 0).rich_texts(vec![RichText::Plain("Hi".to_string())]);
    assert_eq!(quote.rich_texts_decoded().len(), 1);
}

#[test]
fn nested_rich_messages_and_commands_are_validated_before_transport() {
    assert!(InputRichMessage::new().validate().is_err());
    assert!(InputRichMessage::new()
        .html("Hi")
        .markdown("Hi")
        .validate()
        .is_err());
    assert!(InputRichMessage::new().html("Hi").validate().is_ok());
    assert!(methods::SendRichMessage::new(InputRichMessage::new())
        .validate()
        .is_err());
    assert!(
        methods::SetMyCommands::new(vec![BotCommand::new("BAD".into(), "Description".into())])
            .validate()
            .is_err()
    );
    assert!(
        methods::SetMyCommands::new(vec![BotCommand::new("start".into(), "Start".into())])
            .validate()
            .is_ok()
    );
    assert!(File::new("id".into(), "unique".into())
        .download_url("1:test")
        .is_err());
    assert!(!WebhookInfo::new("".into(), false, 0).is_set());
    let msg = Message::new(1, 1, Chat::new(1, "private".into())).show_caption_above_media(True);
    assert!(msg.is_caption_above());
}

#[test]
fn display_names_preserve_java_whitespace_rules() {
    let user = User::new(1, false, " A ".into()).last_name(" B ");
    assert_eq!(user.full_name(), " A   B ");
    assert!(user.username(" ").mention().starts_with("<a href="));
    let chat = Chat::new(1, "private".into())
        .first_name(" A ")
        .last_name("");
    assert_eq!(chat.display_name(), " A  ");
    assert_eq!(
        Chat::new(1, "private".into()).last_name("B").display_name(),
        "Unknown"
    );
}

#[test]
fn sticker_and_boost_helpers_keep_flags_and_expiry_semantics() {
    let sticker =
        Sticker::new("f".into(), "u".into(), "regular".into(), 1, 1, false, false).set_name("set");
    assert!(sticker.is_regular());
    assert!(!sticker.is_mask());
    assert!(!sticker.is_moving());
    assert_eq!(
        sticker.sticker_link().as_deref(),
        Some("https://t.me/addstickers/set")
    );
    assert!(sticker.clone().is_video(true).is_moving());
    let set = StickerSet::new(
        "set".into(),
        "Title".into(),
        "regular".into(),
        vec![sticker],
    );
    assert_eq!(set.count(), 1);
    assert_eq!(set.url(), "https://t.me/addstickers/set");
    let boost = ChatBoost::new(
        "b".into(),
        1,
        100,
        ChatBoostSourcePremium::new(User::new(1, false, "A".into())).into(),
    );
    assert!(!boost.is_expired_at(100));
    assert!(boost.is_expired_at(101));
}

#[test]
fn tied_photo_sizes_preserve_the_java_first_winner() {
    let message = Message::new(1, 1, Chat::new(1, "private".into())).photo(vec![
        PhotoSize::new("first".into(), "a".into(), 10, 10),
        PhotoSize::new("second".into(), "b".into(), 10, 10),
    ]);
    assert_eq!(message.best_photo_id(), Some("first"));
}
