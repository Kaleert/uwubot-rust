use nyagram::api::{
    methods::{AnswerPreCheckoutQuery, AnswerShippingQuery},
    objects::{LabeledPrice, ShippingOption},
    TelegramMethod,
};

#[test]
fn checkout_rejection_requires_a_reason_and_a_query_id() {
    assert!(AnswerPreCheckoutQuery::new("query".into(), true)
        .validate()
        .is_ok());
    assert!(AnswerPreCheckoutQuery::new("".into(), true)
        .validate()
        .is_err());
    assert!(AnswerPreCheckoutQuery::new("query".into(), false)
        .validate()
        .is_err());
    assert!(AnswerPreCheckoutQuery::new("query".into(), false)
        .error_message(" ")
        .validate()
        .is_err());
    assert!(AnswerPreCheckoutQuery::new("query".into(), false)
        .error_message("No stock")
        .validate()
        .is_ok());
}
#[test]
fn shipping_requires_options_for_approval_and_a_reason_for_rejection() {
    assert!(AnswerShippingQuery::new("q".into(), true)
        .validate()
        .is_err());
    assert!(AnswerShippingQuery::new("q".into(), true)
        .shipping_options(vec![])
        .validate()
        .is_err());
    assert!(AnswerShippingQuery::new("q".into(), false)
        .validate()
        .is_err());
    assert!(AnswerShippingQuery::new("q".into(), false)
        .error_message("No delivery")
        .validate()
        .is_ok());
    assert!(AnswerShippingQuery::new("q".into(), true)
        .shipping_options(vec![ShippingOption::new(
            "id".into(),
            "Name".into(),
            vec![LabeledPrice::new("Shipping".into(), 100)]
        )])
        .validate()
        .is_ok());
}
