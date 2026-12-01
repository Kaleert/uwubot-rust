use nyagram::api::{methods::*, objects::*, ChatId, CollectFiles, InputFile, TelegramMethod, True};
use serde_json::json;
#[test]
fn generated_schema_covers_all_reviewed_methods_and_has_no_unresolved_results() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/bot-api-10.4.json")).unwrap();
    assert_eq!(schema["version"], "10.4");
    assert_eq!(schema["types"].as_object().unwrap().len(), 425);
    assert_eq!(schema["methods"].as_object().unwrap().len(), 193);
    for (name, method) in schema["methods"].as_object().unwrap() {
        assert!(method["returns"].is_string(), "{name}");
    }
    fn returns<M: TelegramMethod<Response = T>, T>() {}
    returns::<CopyMessage, MessageId>();
    returns::<GetMyName, BotName>();
    returns::<SendMediaGroup, Vec<Message>>();
    returns::<CreateInvoiceLink, String>();
    returns::<GetMyStarBalance, StarAmount>();
}

#[test]
fn current_bot_api_shapes_cover_legacy_java_migration_types() {
    let balance = serde_json::from_value::<StarAmount>(json!({
        "amount": 5,
        "nanostar_amount": 123
    }))
    .unwrap();
    assert_eq!(balance.amount, 5);
    assert_eq!(balance.nanostar_amount, Some(123));

    let button =
        KeyboardButton::new("Выбрать".into()).request_users(KeyboardButtonRequestUsers::new(42));
    assert_eq!(
        serde_json::to_value(button).unwrap(),
        json!({"text":"Выбрать","request_users":{"request_id":42}})
    );

    let heading: InputRichBlock =
        InputRichBlockSectionHeading::new(RichText::Plain("Title".into()), 2).into();
    let expected = json!({"type":"heading","text":"Title","size":2});
    assert_eq!(serde_json::to_value(heading).unwrap(), expected);
    assert!(matches!(
        serde_json::from_value::<InputRichBlock>(expected).unwrap(),
        InputRichBlock::InputRichBlockSectionHeading(_)
    ));
}

#[test]
fn union_discriminators_select_correct_variants_and_reject_unknown_tags() {
    let reaction: ReactionType =
        serde_json::from_value(json!({"type":"custom_emoji","custom_emoji_id":"x"})).unwrap();
    assert!(matches!(reaction, ReactionType::ReactionTypeCustomEmoji(_)));
    assert!(serde_json::from_value::<ReactionType>(json!({"type":"future"})).is_err());
    let inaccessible: MaybeInaccessibleMessage =
        serde_json::from_value(json!({"message_id":1,"date":0,"chat":{"id":1,"type":"private"}}))
            .unwrap();
    assert!(matches!(
        inaccessible,
        MaybeInaccessibleMessage::InaccessibleMessage(_)
    ));
    let accessible: MaybeInaccessibleMessage =
        serde_json::from_value(json!({"message_id":1,"date":10,"chat":{"id":1,"type":"private"}}))
            .unwrap();
    assert!(matches!(accessible, MaybeInaccessibleMessage::Message(_)));
    assert!(serde_json::from_value::<True>(json!(false)).is_err());
}
#[test]
fn rich_text_accepts_plain_sequences_and_typed_elements() {
    let text = json!(["plain",{"type":"bold","text":"bold"},["nested"]]);
    let value: RichText = serde_json::from_value(text.clone()).unwrap();
    assert_eq!(serde_json::to_value(value).unwrap(), text);
}
#[test]
fn requests_validate_required_fields_and_collect_nested_attachments() {
    assert!(SendPhoto::default().validate().is_err());
    let file = InputFile::bytes("photo.jpg", vec![1, 2, 3]).unwrap();
    let reference = InputFile::reference("known-id");
    let media: InputMediaPhoto =
        serde_json::from_value(json!({"type":"photo","media":"placeholder"})).unwrap();
    let media = InputMediaPhoto {
        media: file.clone(),
        ..media
    };
    let method = SendMediaGroup::new(ChatId::Id(1), vec![media.clone().into(), media.into()]);
    assert!(method.validate().is_ok());
    let files = method.attachments();
    assert_eq!(files.len(), 2);
    assert_eq!(
        serde_json::to_value(&files[0]).unwrap(),
        serde_json::to_value(&file).unwrap()
    );
    let mut collected = Vec::new();
    reference.collect_files(&mut collected);
    assert!(collected.is_empty());
    let json = serde_json::to_value(method).unwrap();
    assert!(json["media"][0]["media"]
        .as_str()
        .unwrap()
        .starts_with("attach://nyagram_"));
}

#[test]
fn input_venue_content_is_not_silently_downgraded_to_location() {
    // An untagged Location variant accepts latitude/longitude and otherwise
    // ignores venue-only fields unless the more specific Venue comes first.
    let venue = json!({
        "latitude": 55.75,
        "longitude": 37.61,
        "title": "Cafe",
        "address": "Tverskaya"
    });
    let content: InputMessageContent = serde_json::from_value(venue.clone()).unwrap();
    assert!(matches!(
        content,
        InputMessageContent::InputVenueMessageContent(_)
    ));
    assert_eq!(serde_json::to_value(content).unwrap(), venue);
    let location: InputMessageContent = serde_json::from_value(json!({
        "latitude": 55.75,
        "longitude": 37.61
    }))
    .unwrap();
    assert!(matches!(
        location,
        InputMessageContent::InputLocationMessageContent(_)
    ));
}
