use nyagram::{callback::CompiledCallbackPattern, Arguments, FromArgument};
use serde_json::{json, Value};
use std::time::Duration;

#[test]
fn runtime_parsers_match_original_java_fixtures() {
    let input: Value =
        serde_json::from_str(include_str!("fixtures/java-runtime-behavior.json")).unwrap();
    for (index, case) in input["cases"].as_array().unwrap().iter().enumerate() {
        let raw = case["input"].as_str().unwrap();
        let result=match case["type"].as_str().unwrap() {
            "bool"=>bool::from_argument(raw).map(|v|json!({"ok":true,"value":v})),
            "double"=>f64::from_argument(raw).map(|v|json!({"ok":true,"value":v})),
            "duration"=>Duration::from_optional_argument(raw).map(|v|json!({"ok":true,"seconds":v.map(|v|v.as_secs())})),
            "callback"=>CompiledCallbackPattern::compile(case["pattern"].as_str().unwrap()).map(|p|json!({"ok":true,"matches":p.is_match(raw),"variables":p.variables(raw).unwrap_or_default()})),
            #[cfg(feature="numbers")]
            "bigint"=>nyagram::BigInt::from_argument(raw).map(|v|json!({"ok":true,"value":v.to_string()})),
            #[cfg(feature="numbers")]
            "bigdecimal"=>nyagram::BigDecimal::from_argument(raw).map(|v|{let (coefficient,scale)=v.as_bigint_and_exponent();json!({"ok":true,"coefficient":coefficient.to_string(),"scale":scale})}),
            #[cfg(not(feature="numbers"))]
            "bigint"|"bigdecimal"=>continue,
            kind=>panic!("Unknown fixture {kind}"),
        };
        let actual = result.unwrap_or(json!({"ok":false}));
        assert_eq!(actual, case["expected"], "fixture {index}: {case}");
    }
}

#[test]
fn argument_separator_is_consumed_once_and_duplicate_flags_leave_tokens_intact() {
    let mut args = Arguments::new(
        ["--force", "--", "value", "--", "-f"]
            .map(String::from)
            .into(),
    );
    assert!(args.flag("force", Some('f')).unwrap());
    assert_eq!(args.required::<String>("value").unwrap(), "value");
    assert!(!args.flag("force", Some('f')).unwrap());
    assert_eq!(args.rest::<String>().unwrap(), ["--", "-f"]);
    args.finish().unwrap();

    let mut args = Arguments::new(["--", "value", "--"].map(String::from).into());
    assert_eq!(args.required::<String>("value").unwrap(), "value");
    assert!(args.finish().is_err());

    let mut args = Arguments::new(["--force", "value", "-f"].map(String::from).into());
    assert!(args.flag("force", Some('f')).is_err());
    assert_eq!(args.rest::<String>().unwrap(), ["--force", "value", "-f"]);
}

#[test]
fn integer_ranges_and_callback_byte_limits_remain_strict() {
    assert_eq!(
        u128::from_argument(&u128::MAX.to_string()).unwrap(),
        u128::MAX
    );
    assert_eq!(
        i128::from_argument(&i128::MIN.to_string()).unwrap(),
        i128::MIN
    );
    assert!(u128::from_argument("-1").is_err());
    let literal = "я".repeat(32);
    let p = CompiledCallbackPattern::compile(&literal).unwrap();
    assert!(p.is_match(&literal));
    assert!(p.variables(&literal).unwrap().is_empty());
    assert!(!p.is_match(&(literal.clone() + "x")));
    assert!(CompiledCallbackPattern::compile(&(literal + "x")).is_err());
    let variable = CompiledCallbackPattern::compile("{value}").unwrap();
    assert!(!variable.is_match(&"x".repeat(65)));
}

#[cfg(feature = "fsm")]
#[tokio::test]
async fn starting_a_fresh_session_resets_data_atomically() {
    use nyagram::prelude::*;
    let manager = SessionManager::default();
    let session = manager.session::<String>(SessionKey {
        chat_id: 1,
        user_id: 2,
    });
    session.set_state("old".into()).await.unwrap();
    session.set_data("old", "value").await.unwrap();
    session.start("new".into()).await.unwrap();
    assert_eq!(session.state().await.unwrap().as_deref(), Some("new"));
    assert_eq!(session.data::<String>("old").await.unwrap(), None);
    session.set_data("keep", 1).await.unwrap();
    session.set_state("step".into()).await.unwrap();
    assert_eq!(session.data::<u64>("keep").await.unwrap(), Some(1));
}

#[cfg(feature = "fsm")]
#[tokio::test]
async fn wizard_restart_clears_old_data_and_go_to_preserves_it() {
    use nyagram::fsm::wizard::{Wizard, WizardState};
    use nyagram::prelude::*;
    let wizard = Wizard::new("signup", vec![2, 8]).unwrap();
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command("/restart", move |ctx| {
            let wizard = wizard.clone();
            async move {
                let session = ctx.session::<WizardState>()?;
                session.set_data("old", "value").await?;
                wizard.restart(&ctx).await?;
                assert_eq!(session.state().await?.unwrap().step, 2);
                assert!(session.data::<String>("old").await?.is_none());
                session.set_data("keep", 1).await?;
                wizard.go_to(&ctx, 8).await?;
                assert_eq!(session.data::<u64>("keep").await?, Some(1));
                wizard.start(&ctx).await?;
                assert_eq!(session.data::<u64>("keep").await?, Some(1));
                Ok(())
            }
        }))
        .build()
        .unwrap();
    let update=serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":2,"is_bot":false,"first_name":"A"},"text":"/restart"}})).unwrap();
    assert!(app.dispatch(update).await.unwrap());
}

#[cfg(all(feature = "numbers", feature = "macros"))]
#[nyagram::command("/numbers")]
async fn numbers(
    #[arg] integer: nyagram::BigInt,
    #[arg] precise: nyagram::BigDecimal,
) -> nyagram::Result<()> {
    assert_eq!(
        integer.to_string(),
        "999999999999999999999999999999999999999"
    );
    assert_eq!(
        precise.to_string(),
        "12345678901234567890.000000000000000001"
    );
    Ok(())
}
#[cfg(all(feature = "numbers", feature = "macros"))]
#[tokio::test]
async fn macro_handlers_extract_numbers_without_rounding() {
    use nyagram::prelude::*;
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .command(numbers)
        .build()
        .unwrap();
    let update=serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"text":"/numbers 999999999999999999999999999999999999999 12345678901234567890,000000000000000001"}})).unwrap();
    assert!(app.dispatch(update).await.unwrap());
}
