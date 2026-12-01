use nyagram::api::{methods::*, objects::*, Bot, Error, InputFile, TelegramMethod};

fn rejects(request: &impl TelegramMethod, field: &str) {
    match request.validate() {
        Err(Error::Configuration(reason)) => assert!(reason.contains(field), "{reason}"),
        result => panic!("expected configuration error for {field}, got {result:?}"),
    }
}

#[test]
fn sends_with_ephemeral_parameters_require_a_chat_or_a_callback() {
    let file = InputFile::reference("test-file-id");
    let callback = EphemeralMessageParameters::new().callback_query_id("callback");
    let blank_callback = EphemeralMessageParameters::new().callback_query_id("\u{2003}");

    macro_rules! check_target {
        ($request:expr) => {{
            let request = $request;
            rejects(&request, "chat_id");
            rejects(
                &request
                    .clone()
                    .ephemeral_message_parameters(blank_callback.clone()),
                "chat_id",
            );
            assert!(request.clone().chat_id(42).validate().is_ok());
            assert!(request
                .ephemeral_message_parameters(callback.clone())
                .validate()
                .is_ok());
        }};
    }

    check_target!(SendMessage::new("hello".into()));
    check_target!(SendRichMessage::new(
        InputRichMessage::new().markdown("hello")
    ));
    check_target!(SendPhoto::new(file.clone()));
    check_target!(SendAudio::new(file.clone()));
    check_target!(SendDocument::new(file.clone()));
    check_target!(SendVideo::new(file.clone()));
    check_target!(SendAnimation::new(file.clone()));
    check_target!(SendVoice::new(file.clone()));
    check_target!(SendVideoNote::new(file.clone()));
    check_target!(SendSticker::new(file.clone()));
    check_target!(SendLivePhoto::new(file.clone(), file));
    check_target!(SendLocation::new(1.0, 2.0));
    check_target!(SendVenue::new(1.0, 2.0, "Place".into(), "Address".into()));
    check_target!(SendContact::new("123".into(), "Name".into()));

    let message = SendMessage::new("hello".into());
    rejects(&message.clone().chat_id("\u{2003}"), "chat_id");
    assert!(message.chat_id("\u{00a0}").validate().is_ok());
    rejects(&SendPhoto::new("photo".into()).chat_id(""), "chat_id");
    rejects(&SendLocation::new(1.0, 2.0).chat_id(""), "chat_id");
}

#[test]
fn markup_is_excluded_from_local_text_and_caption_limits() {
    let text = "a".repeat(4096);
    let request = SendMessage::new(format!("<b>{text}</b>")).chat_id(42);
    rejects(&request, "text");
    assert!(request.parse_mode("HTML").validate().is_ok());
    let edit = EditMessageText::new()
        .inline_message_id("inline")
        .text(format!("*{text}*"))
        .parse_mode("MarkdownV2");
    assert!(edit.clone().validate().is_ok());
    rejects(&edit.text(""), "text");

    let caption = format!("<b>{}</b>", "a".repeat(1024));
    let photo = SendPhoto::new("file-id".into())
        .chat_id(42)
        .caption(caption);
    rejects(&photo, "caption");
    assert!(photo.parse_mode("HTML").validate().is_ok());
}

#[test]
fn polling_and_callback_boundary_values_match_java() {
    let updates = GetUpdates::new();
    assert!(updates.clone().validate().is_ok());
    assert!(updates.clone().limit(1).timeout(0).validate().is_ok());
    assert!(updates.clone().limit(100).validate().is_ok());
    rejects(&updates.clone().limit(101), "limit");
    rejects(&updates.clone().limit(0), "limit");
    rejects(&updates.timeout(-1), "timeout");
    rejects(
        &AnswerCallbackQuery::new(String::new()),
        "callback_query_id",
    );
    let callback = AnswerCallbackQuery::new("query".into());
    assert!(callback.clone().text("").validate().is_ok());
    let boundary = "😀".repeat(100);
    assert!(callback.clone().text(&boundary).validate().is_ok());
    rejects(&callback.text(boundary + "a"), "text");
}

#[test]
fn edits_validate_target_and_personal_chat_limits() {
    let edit = EditMessageText::new().text("hello");
    assert!(edit.clone().chat_id(42).message_id(1).validate().is_ok());
    assert!(edit.clone().inline_message_id("inline").validate().is_ok());
    rejects(
        &edit.chat_id(42).message_id(1).inline_message_id("inline"),
        "cannot provide both",
    );
    rejects(
        &EditMessageCaption::new()
            .chat_id(42)
            .message_id(1)
            .inline_message_id("inline"),
        "cannot provide both",
    );
    assert!(GetUserPersonalChatMessages::new(42, 1).validate().is_ok());
    assert!(GetUserPersonalChatMessages::new(42, 20).validate().is_ok());
    rejects(&GetUserPersonalChatMessages::new(42, 0), "limit");
    rejects(&GetUserPersonalChatMessages::new(42, 21), "limit");
}

#[test]
fn media_markup_widget_and_live_location_edits_require_one_complete_target() {
    macro_rules! check_target {
        ($request:expr) => {{
            let request = $request;
            assert!(request.clone().chat_id(42).message_id(5).validate().is_ok());
            assert!(request
                .clone()
                .inline_message_id("inline")
                .validate()
                .is_ok());
            rejects(&request.clone().chat_id(42), "chat_id and message_id");
            rejects(&request.clone().message_id(5), "chat_id and message_id");
            rejects(&request.clone().inline_message_id(""), "inline_message_id");
            rejects(
                &request.clone().chat_id("").message_id(5),
                "chat_id cannot be empty",
            );
            rejects(
                &request.clone().chat_id(42).inline_message_id("inline"),
                "cannot provide both",
            );
            rejects(
                &request.clone().message_id(5).inline_message_id("inline"),
                "cannot provide both",
            );
            rejects(
                &request
                    .chat_id(42)
                    .message_id(5)
                    .inline_message_id("inline"),
                "cannot provide both",
            );
        }};
    }

    check_target!(EditMessageMedia::new(
        InputMediaPhoto::new("file-id".into()).into()
    ));
    check_target!(EditMessageReplyMarkup::new());
    check_target!(EditMessageWidgetData::new());
    check_target!(EditMessageLiveLocation::new(0.0, 0.0));
    check_target!(StopMessageLiveLocation::new());
}

#[test]
fn text_edits_require_content_and_complete_unambiguous_targets() {
    let rich = InputRichMessage::new().markdown("hello");
    let edit = EditMessageText::new().inline_message_id("inline");
    rejects(&edit, "text or rich_message");
    rejects(&edit.clone().text(""), "text");
    assert!(edit.clone().rich_message(rich.clone()).validate().is_ok());
    rejects(
        &edit.clone().text("hello").chat_id(42),
        "cannot provide both",
    );
    rejects(&edit.text("hello").message_id(1), "cannot provide both");
    rejects(
        &EditMessageText::new()
            .chat_id(42)
            .message_id(1)
            .inline_message_id("")
            .text("hello"),
        "cannot provide both",
    );
    assert!(EditMessageCaption::new()
        .chat_id(42)
        .message_id(1)
        .validate()
        .is_ok());

    let ephemeral = EditEphemeralMessageText::new(42.into(), 7, 1);
    rejects(&ephemeral, "text or rich_message");
    assert!(ephemeral.clone().text("hello").validate().is_ok());
    assert!(ephemeral.rich_message(rich).validate().is_ok());
}

#[test]
fn webhook_requests_validate_fields_and_keep_local_server_limits() {
    let request = SetWebhook::new("https://example.com/hook".into());
    assert!(request.validate().is_ok());
    rejects(&request.clone().url(""), "URL");
    rejects(&request.clone().url("https://user@example.com/hook"), "URL");
    rejects(
        &request.clone().url("https://example.com/hook#fragment"),
        "URL",
    );
    rejects(&request.clone().secret_token("bad secret"), "secret");
    rejects(&request.clone().max_connections(0), "max_connections");
    rejects(&request.clone().certificate(""), "certificate");
    let local = request
        .url("http://127.0.0.1:8080/hook")
        .max_connections(100_000);
    assert!(local.validate().is_ok());
    assert!(!format!("{:?}", local.clone().secret_token("hidden-token")).contains("hidden-token"));
    rejects(&local.max_connections(100_001), "max_connections");
}

#[test]
fn media_edits_validate_files_and_keep_inline_references() {
    let upload = InputFile::bytes("image.jpg", bytes::Bytes::from_static(b"image")).unwrap();
    let request = EditMessageMedia::new(InputMediaPhoto::new(upload.clone()).into());
    rejects(
        &request.clone().inline_message_id("inline"),
        "cannot upload",
    );
    assert!(request.chat_id(42).message_id(1).validate().is_ok());

    let with_thumbnail = InputMediaVideo::new("file-id".into()).thumbnail(upload);
    rejects(
        &EditMessageMedia::new(with_thumbnail.into()).inline_message_id("inline"),
        "cannot upload",
    );
    for reference in ["file-id", "https://example.com/photo.jpg"] {
        assert!(
            EditMessageMedia::new(InputMediaPhoto::new(reference.into()).into())
                .inline_message_id("inline")
                .validate()
                .is_ok()
        );
    }
    rejects(
        &EditEphemeralMessageMedia::new(42.into(), 7, 1, InputMediaPhoto::new("".into()).into()),
        "file ID or URL",
    );
}

#[test]
fn forum_names_and_colors_validate_before_transport() {
    let boundary = "😀".repeat(64);
    let create = CreateForumTopic::new(42.into(), boundary.clone());
    assert!(create
        .clone()
        .icon_color(nyagram::api::ForumIconColor::Blue)
        .validate()
        .is_ok());
    rejects(&create.clone().icon_color(1), "icon_color");
    rejects(&create.clone().name(""), "name");
    rejects(&create.clone().name(boundary + "a"), "name");
    rejects(&create.chat_id(""), "chat_id");
    let edit = EditForumTopic::new(42.into(), 1);
    assert!(edit.clone().name("").validate().is_ok());
    rejects(&edit.name("a".repeat(129)), "name");
    rejects(&EditGeneralForumTopic::new(42.into(), "".into()), "name");
}

#[test]
fn polls_follow_current_option_and_quiz_rules() {
    let options = |count: usize| {
        (0..count)
            .map(|id| InputPollOption::of(id.to_string()))
            .collect::<Vec<_>>()
    };
    let poll = |count| SendPoll::new(42.into(), "Question?".into(), options(count));
    assert!(poll(1).validate().is_ok());
    assert!(poll(12).validate().is_ok());
    rejects(&poll(0), "options");
    rejects(&poll(13), "options");
    rejects(&poll(2).kind("other"), "poll type");
    rejects(&poll(2).question(""), "question");
    rejects(&poll(2).question("a".repeat(301)), "question");
    rejects(
        &poll(2).options(vec![InputPollOption::of("a".repeat(101))]),
        "option text",
    );
    let quiz = poll(3).kind("quiz");
    rejects(&quiz, "correct_option_ids");
    assert!(quiz
        .clone()
        .correct_option_ids(vec![0, 2])
        .validate()
        .is_ok());
    for indices in [vec![0, 0], vec![2, 1], vec![3], vec![-1]] {
        rejects(
            &quiz.clone().correct_option_ids(indices),
            "correct_option_ids",
        );
    }
    rejects(
        &quiz
            .correct_option_ids(vec![0])
            .is_anonymous(false)
            .allow_adding_options(true),
        "allow_adding_options",
    );
}

#[test]
fn poll_timing_and_adding_options_enforce_cross_field_rules() {
    let poll = SendPoll::new(
        42.into(),
        "Question?".into(),
        vec![InputPollOption::of("Yes")],
    );
    assert!(poll.clone().open_period(5).validate().is_ok());
    assert!(poll.clone().open_period(2_628_000).validate().is_ok());
    rejects(&poll.clone().open_period(4), "open_period");
    rejects(&poll.clone().open_period(2_628_001), "open_period");
    rejects(
        &poll.clone().open_period(5).close_date(2_000_000_000),
        "close_date",
    );
    rejects(
        &poll.clone().allow_adding_options(true),
        "allow_adding_options",
    );
    assert!(poll
        .allow_adding_options(true)
        .is_anonymous(false)
        .validate()
        .is_ok());
}

#[test]
fn coordinates_and_live_parameters_validate_at_the_boundaries() {
    let location = SendLocation::new(-90.0, 180.0).chat_id(42);
    assert!(location
        .clone()
        .horizontal_accuracy(1500.0)
        .heading(360)
        .proximity_alert_radius(100_000)
        .live_period(86_400)
        .validate()
        .is_ok());
    assert!(location.clone().live_period(i32::MAX).validate().is_ok());
    rejects(&location.clone().latitude(f64::NAN), "latitude");
    rejects(&location.clone().longitude(-180.1), "longitude");
    rejects(
        &location.clone().horizontal_accuracy(f64::INFINITY),
        "horizontal_accuracy",
    );
    rejects(&location.clone().heading(0), "heading");
    rejects(
        &location.clone().proximity_alert_radius(100_001),
        "proximity_alert_radius",
    );
    rejects(&location.clone().live_period(59), "live_period");
    let ephemeral = SendLocation::new(0.0, 0.0).ephemeral_message_parameters(
        EphemeralMessageParameters::new().callback_query_id("callback"),
    );
    assert!(ephemeral.clone().live_period(0).validate().is_ok());
    rejects(&ephemeral.live_period(60), "live_period");
    let edit = EditMessageLiveLocation::new(90.0, -180.0).inline_message_id("inline");
    assert!(edit.clone().validate().is_ok());
    rejects(&edit.horizontal_accuracy(-1.0), "horizontal_accuracy");
    rejects(
        &SendVenue::new(0.0, 0.0, "Place".into(), "".into()).chat_id(42),
        "address",
    );
}

#[test]
fn drafts_and_reactions_enforce_bot_api_limits() {
    let draft = SendMessageDraft::new(42, -7);
    assert!(draft.validate().is_ok());
    assert!(draft.clone().text("").validate().is_ok());
    assert!(draft.clone().text("x".repeat(4096)).validate().is_ok());
    rejects(&draft.clone().draft_id(0), "draft_id");
    rejects(&draft.clone().text("x".repeat(4097)), "draft text");
    assert!(draft
        .text(format!("<b>{}</b>", "x".repeat(4096)))
        .parse_mode("HTML")
        .validate()
        .is_ok());

    let request = SetMessageReaction::new(42.into(), 1);
    let emoji = ReactionTypeEmoji::new("👍".into()).into();
    assert!(request.clone().reaction(vec![]).validate().is_ok());
    assert!(request.clone().reaction(vec![emoji]).validate().is_ok());
    rejects(
        &request
            .clone()
            .reaction(vec![ReactionTypeEmoji::new("".into()).into()]),
        "emoji",
    );
    let custom: ReactionType = ReactionTypeCustomEmoji::new("123".into()).into();
    assert!(request
        .clone()
        .reaction(vec![custom.clone()])
        .validate()
        .is_ok());
    rejects(
        &request.clone().reaction(vec![custom.clone(), custom]),
        "at most one",
    );
    rejects(
        &request
            .clone()
            .reaction(vec![ReactionTypeCustomEmoji::new("".into()).into()]),
        "custom_emoji_id",
    );
    rejects(
        &request
            .clone()
            .reaction(vec![ReactionTypePaid::new().into()]),
        "paid",
    );
    rejects(&request.chat_id(""), "chat_id");
    rejects(&DeleteMessage::new("".into(), 1), "chat_id");
}

#[test]
fn inline_queries_allow_empty_results_and_limit_count_and_offset() {
    let request = AnswerInlineQuery::new("query".into(), vec![]);
    assert!(request.validate().is_ok());
    rejects(&request.clone().inline_query_id(""), "inline_query_id");
    assert!(request
        .clone()
        .next_offset("é".repeat(32))
        .validate()
        .is_ok());
    rejects(&request.clone().next_offset("é".repeat(33)), "next_offset");
    let result = |id: usize| {
        InlineQueryResultArticle::new(
            id.to_string(),
            "Title".into(),
            InputTextMessageContent::new("Text".into()).into(),
        )
        .into()
    };
    assert!(request
        .clone()
        .results((0..50).map(result).collect::<Vec<_>>())
        .validate()
        .is_ok());
    rejects(
        &request.results((0..51).map(result).collect::<Vec<_>>()),
        "50 results",
    );
}

#[test]
fn bulk_messages_enforce_size_and_order_only_for_copying_and_forwarding() {
    let chat = 42.into();
    assert!(CopyMessages::new(42.into(), 1.into(), (1..=100).collect())
        .validate()
        .is_ok());
    rejects(
        &CopyMessages::new(42.into(), 1.into(), vec![2, 1]),
        "strictly increasing",
    );
    rejects(
        &ForwardMessages::new(42.into(), 1.into(), vec![1, 1]),
        "strictly increasing",
    );
    rejects(
        &ForwardMessages::new(42.into(), 1.into(), vec![]),
        "message_ids",
    );
    assert!(DeleteMessages::new(chat, vec![2, 1]).validate().is_ok());
    rejects(&DeleteMessages::new("".into(), vec![1]), "chat_id");
    rejects(
        &DeleteBusinessMessages::new("business".into(), (1..=101).collect()),
        "message_ids",
    );
}

#[test]
fn media_albums_validate_file_references_and_compatible_types() {
    let photo = InputMediaPhoto::new("photo".into());
    let video = InputMediaVideo::new("video".into());
    let audio = InputMediaAudio::new("audio".into());
    let empty = InputMediaPhoto::new("".into());
    let album = |media| SendMediaGroup::new(42.into(), media);
    assert!(album(vec![photo.clone().into(), video.into()])
        .validate()
        .is_ok());
    assert!(album(vec![audio.clone().into(), audio.clone().into()])
        .validate()
        .is_ok());
    rejects(
        &album(vec![photo.clone().into(), audio.into()]),
        "only that type",
    );
    rejects(
        &album(vec![photo.clone().into(), empty.into()]),
        "file ID or URL",
    );
    rejects(&album(vec![photo.into()]), "2-10");
}

#[tokio::test]
async fn client_validates_requests_before_transport() {
    let bot = Bot::with_base_url("1:test", "http://127.0.0.1:1").unwrap();
    assert!(matches!(
        bot.execute(SendMessage::new("hello".into())).await,
        Err(Error::Configuration(reason)) if reason.contains("chat_id")
    ));
    assert!(matches!(
        bot.answer_callback_query("", None).await,
        Err(Error::Configuration(reason)) if reason.contains("callback_query_id")
    ));
    assert!(matches!(
        bot.execute(SetWebhook::new("".into())).await,
        Err(Error::Configuration(reason)) if reason.contains("webhook URL")
    ));
    assert!(matches!(
        bot.edit_message_text(42, 1, "").await,
        Err(Error::Configuration(reason)) if reason.contains("text")
    ));
    assert!(matches!(
        bot.edit_inline_message_text("", "hello").await,
        Err(Error::Configuration(reason)) if reason.contains("inline_message_id")
    ));
    let actions = nyagram::feature::system::ChatActionService::new(bot);
    assert!(matches!(
        actions.send(42, "").await,
        Err(nyagram::Error::Api(Error::Configuration(reason))) if reason.contains("action")
    ));
}

#[tokio::test]
async fn bot_shortcuts_share_typed_validation_without_default_features() {
    let bot = Bot::with_base_url("1:test", "http://127.0.0.1:1").unwrap();
    for (result, field) in [
        (bot.delete_message("", 1).await, "chat_id"),
        (bot.send_chat_action(42, "").await, "action"),
        (bot.send_chat_action("", "typing").await, "chat_id"),
        (bot.pin_chat_message("", 1).await, "chat_id"),
        (bot.unpin_chat_message("", 1).await, "chat_id"),
        (bot.set_message_reaction(42, 1, "").await, "emoji"),
    ] {
        assert!(matches!(result, Err(Error::Configuration(reason)) if reason.contains(field)));
    }
    for (result, field) in [
        (bot.send_photo_by_id(42, "").await, "photo"),
        (bot.send_document_by_id(42, "").await, "document"),
        (bot.send_audio_by_id(42, "").await, "audio"),
        (bot.send_video_by_id(42, "").await, "video"),
    ] {
        assert!(matches!(result, Err(Error::Configuration(reason)) if reason.contains(field)));
    }
}
