#![cfg(feature = "i18n")]
use nyagram::{i18n::LocaleService, prelude::*};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[test]
fn regional_script_and_default_fallback_are_key_specific() {
    let service = LocaleService::new("en")
        .unwrap()
        .with_json(
            "en",
            r#"{"greeting":"Hello {name}","only_default":"Default"}"#,
        )
        .unwrap()
        .with_json("zh", r#"{"greeting":"你好 {name}"}"#)
        .unwrap()
        .with_json("zh-Hant", r#"{"script":"Traditional"}"#)
        .unwrap()
        .with_json("zh-Hant-TW", r#"{"region":"Taiwan"}"#)
        .unwrap();
    for (key, expected) in [
        ("region", "Taiwan"),
        ("script", "Traditional"),
        ("only_default", "Default"),
    ] {
        assert_eq!(
            service
                .translate("ZH_hant_TW", key)
                .unwrap()
                .render()
                .unwrap(),
            expected
        );
    }
    assert_eq!(
        service
            .translate("zh-Hant-TW", "greeting")
            .unwrap()
            .param("name", "Alice")
            .render()
            .unwrap(),
        "你好 Alice"
    );
    assert_eq!(
        service
            .translate("unknown", "greeting")
            .unwrap()
            .param("name", "Bob")
            .render()
            .unwrap(),
        "Hello Bob"
    );
}
#[test]
fn placeholders_are_literal_non_recursive_and_support_escaped_braces() {
    let service = LocaleService::default()
        .with_json("en", r#"{"greet":"{{{name}}} {name} {count}"}"#)
        .unwrap();
    assert_eq!(
        service
            .translate("en", "greet")
            .unwrap()
            .param("name", "{count}")
            .param("count", 2)
            .render()
            .unwrap(),
        "{{count}} {count} 2"
    );
    assert!(matches!(
        service
            .translate("en", "greet")
            .unwrap()
            .param("name", "A")
            .render(),
        Err(Error::Translation(_))
    ));
    assert!(service.translate("en", "missing").is_err());
}
#[test]
fn malformed_catalogs_locales_templates_and_framework_placeholders_are_rejected() {
    for input in [
        "[]",
        "null",
        r#"{"a":3}"#,
        r#"{"a":true}"#,
        r#"{"a":["x"]}"#,
        r#"{"a":{"b":"x"},"a.b":"y"}"#,
        r#"{"":"x"}"#,
        r#"{"a":"{unclosed"}"#,
        r#"{"a":"stray }"}"#,
        r#"{"a":"{}"}"#,
        r#"{"error":{"denied":"{secret}"}}"#,
    ] {
        assert!(
            LocaleService::default().with_json("en", input).is_err(),
            "accepted {input}"
        );
    }
    for locale in ["", "en--US", "../ru", "рус", "en too long"] {
        assert!(LocaleService::new(locale).is_err());
    }
}
#[test]
fn catalog_overrides_do_not_change_cloned_services_or_existing_resolvers() {
    let original = LocaleService::default();
    let resolver = original.translate("en", "help.title").unwrap();
    let modified = original
        .clone()
        .with_json("en", r#"{"help":{"title":"Commands"}}"#)
        .unwrap();
    assert_eq!(resolver.render().unwrap(), "Available commands:");
    assert_eq!(
        original
            .translate("en", "help.title")
            .unwrap()
            .render()
            .unwrap(),
        "Available commands:"
    );
    assert_eq!(
        modified
            .translate("en", "help.title")
            .unwrap()
            .render()
            .unwrap(),
        "Commands"
    );
}
#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<String>>>);
fn message(language: Option<&str>) -> Update {
    serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":7,"is_bot":false,"first_name":"Test","language_code":language},"text":"/inspect"}})).unwrap()
}
fn app(service: LocaleService, output: Output) -> Nyagram {
    Nyagram::new(Bot::new("1:test").unwrap())
        .i18n(service)
        .state(output)
        .handler(
            Handler::command("/inspect", |ctx| async move {
                let output = ctx.state::<Output>()?;
                let translated = ctx
                    .translate("app.greeting")?
                    .param("name", "User")
                    .render()?;
                output
                    .0
                     .0
                    .lock()
                    .unwrap()
                    .push(format!("{}|{translated}", ctx.locale()));
                Ok(())
            })
            .description("Static command description"),
        )
}
#[tokio::test]
async fn context_uses_telegram_language_and_can_override_resolution() {
    let service = LocaleService::default()
        .with_json("ru", r#"{"app":{"greeting":"Привет {name}"}}"#)
        .unwrap()
        .with_json("en", r#"{"app":{"greeting":"Hello {name}"}}"#)
        .unwrap();
    let output = Output::default();
    let dispatcher = app(service.clone(), output.clone()).build().unwrap();
    dispatcher.dispatch(message(Some("en-US"))).await.unwrap();
    dispatcher.dispatch(message(None)).await.unwrap();
    dispatcher
        .dispatch(message(Some("../invalid")))
        .await
        .unwrap();
    assert_eq!(
        *output.0.lock().unwrap(),
        ["en-us|Hello User", "ru|Привет User", "ru|Привет User"]
    );
    let output = Output::default();
    let service = service.resolver(|_: &Context| Some("en".into()));
    app(service, output.clone())
        .build()
        .unwrap()
        .dispatch(message(Some("ru")))
        .await
        .unwrap();
    assert_eq!(*output.0.lock().unwrap(), ["en|Hello User"]);
}
#[tokio::test]
async fn callback_locale_comes_from_the_clicking_user_not_the_bot_message() {
    let output = Arc::new(Mutex::new(String::new()));
    let captured = output.clone();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::callback("test", move |ctx| {
            let output = captured.clone();
            async move {
                *output.lock().unwrap() = ctx.locale();
                Ok(())
            }
        }))
        .build()
        .unwrap();
    let update = serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":7,"is_bot":false,"first_name":"User","language_code":"en"},"data":"test","message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":8,"is_bot":true,"first_name":"Bot","language_code":"ru"}}}})).unwrap();
    dispatcher.dispatch(update).await.unwrap();
    assert_eq!(*output.lock().unwrap(), "en");
}
#[tokio::test]
async fn help_heading_is_localized_and_descriptions_are_left_to_the_application() {
    let output = Arc::new(Mutex::new(String::new()));
    let captured = output.clone();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(
            Handler::command("/inspect", move |ctx| {
                let output = captured.clone();
                async move {
                    let help = ctx.help_text().await?;
                    *output.lock().unwrap() = help;
                    Ok(())
                }
            })
            .description("Описание приложения"),
        )
        .build()
        .unwrap();
    dispatcher.dispatch(message(Some("en"))).await.unwrap();
    let text = output.lock().unwrap();
    assert!(text.starts_with("Available commands:"));
    assert!(text.contains("Описание приложения"));
}
#[tokio::test]
async fn html_help_uses_the_catalog_heading_and_escapes_it() {
    use nyagram::util::HelpGenerator;

    let service = LocaleService::default()
        .with_json("en", r#"{"help":{"title":"Commands < & >"}}"#)
        .unwrap();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .i18n(service)
        .handler(
            Handler::command("/inspect", |ctx| async move {
                let html = HelpGenerator::generate_html(&ctx).await?;
                assert!(html.starts_with("<b>Commands &lt; &amp; &gt;</b>\n\n"));
                assert!(html.contains("Описание &lt;команды&gt;"));
                Ok(())
            })
            .description("Описание <команды>"),
        )
        .build()
        .unwrap();
    assert!(dispatcher.dispatch(message(Some("en-US"))).await.unwrap());
}

#[test]
fn invalid_default_catalog_is_caught_before_dispatch() {
    assert!(Nyagram::new(Bot::new("1:test").unwrap())
        .i18n(LocaleService::new("de").unwrap())
        .build()
        .is_err());
}
