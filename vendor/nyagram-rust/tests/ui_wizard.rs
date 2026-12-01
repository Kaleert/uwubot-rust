#![cfg(feature = "macros")]
use nyagram::prelude::*;
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
struct MenuBot(Arc<AtomicUsize>);
#[nyagram::menu(id = "main", text = "Choose")]
impl MenuBot {
    #[menu_button(row = 2, text = "Second")]
    async fn second(&self) -> Result<()> {
        self.0.fetch_add(2, Ordering::SeqCst);
        Ok(())
    }
    #[menu_button(row = 0, text = "First")]
    async fn first(&self) -> Result<()> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
#[tokio::test]
async fn menu_metadata_and_callback_registration_agree() {
    use nyagram::ui::MenuController;
    let count = Arc::new(AtomicUsize::new(0));
    let menu = MenuBot(count.clone()).menu().unwrap();
    assert_eq!(menu.keyboard.inline_keyboard[0][0].text, "First");
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .menu(MenuBot(count.clone()))
        .build()
        .unwrap();
    let callback=serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":1,"is_bot":false,"first_name":"A"},"data":"ui:main:second"}})).unwrap();
    assert!(app.dispatch(callback).await.unwrap());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert!(Nyagram::new(Bot::new("1:test").unwrap())
        .menu(MenuBot(count.clone()))
        .menu(MenuBot(count))
        .build()
        .is_err());
}
#[test]
fn pagination_clamps_pages_and_maps_only_visible_items() {
    use nyagram::util::pagination::Paginator;
    let paginator = Paginator::new(vec![10, 20, 30, 40, 50], 2, "p")
        .unwrap()
        .header("List\n");
    let page = paginator.build(usize::MAX, |v| v.to_string());
    assert_eq!(page.page, 3);
    assert_eq!(page.total_pages, 3);
    assert!(page.text.contains("5. 50"));
    assert_eq!(
        page.keyboard.inline_keyboard[0][0].callback_data.as_deref(),
        Some("p:2")
    );
    let page = paginator.buttons(1, |v| {
        nyagram::api::InlineKeyboardButton::callback(v.to_string(), v.to_string())
    });
    assert_eq!(page.keyboard.inline_keyboard.len(), 3);
    let empty = Paginator::new(Vec::<i32>::new(), 3, "p")
        .unwrap()
        .build(0, |v| v.to_string());
    assert_eq!(empty.page, 1);
    assert!(empty.keyboard.inline_keyboard.is_empty());
    assert!(Paginator::new(vec![1], 0, "p").is_err());
}
#[cfg(feature = "fsm")]
mod wizard {
    use super::*;
    struct Signup(Arc<AtomicUsize>);
    #[nyagram::scene("signup")]
    impl Signup {
        #[step(2)]
        async fn name(&self, ctx: Context) -> Result<()> {
            self.0.fetch_add(1, Ordering::SeqCst);
            ctx.session::<nyagram::fsm::WizardState>()?
                .set_data("name", "Alice")
                .await?;
            Self::wizard()?.next(&ctx).await
        }
        #[step(8)]
        async fn finish(&self, ctx: Context) -> Result<()> {
            assert_eq!(
                ctx.session::<nyagram::fsm::WizardState>()?
                    .data::<String>("name")
                    .await?,
                Some("Alice".into())
            );
            self.0.fetch_add(10, Ordering::SeqCst);
            Self::wizard()?.next(&ctx).await
        }
    }
    fn message(text: &str) -> Update {
        serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":1,"is_bot":false,"first_name":"A"},"text":text}})).unwrap()
    }
    #[tokio::test]
    async fn scene_transitions_nonconsecutive_steps_and_clears_data() {
        let count = Arc::new(AtomicUsize::new(0));
        let app = Nyagram::new(Bot::new("1:test").unwrap())
            .controller(Signup(count.clone()))
            .handler(Handler::command("/signup", |ctx| async move {
                Signup::wizard()?.start(&ctx).await
            }))
            .build()
            .unwrap();
        app.dispatch(message("/signup")).await.unwrap();
        app.dispatch(message("Alice")).await.unwrap();
        app.dispatch(message("done")).await.unwrap();
        assert!(!app.dispatch(message("later")).await.unwrap());
        assert_eq!(count.load(Ordering::SeqCst), 11);
    }
}
#[cfg(feature = "fsm")]
#[tokio::test]
async fn global_user_sessions_can_follow_java_scope_across_chats() {
    use nyagram::fsm::{SessionManager, SessionScope};
    use std::time::Duration;
    let manager = SessionManager::new(MemorySessions::default(), Duration::from_secs(60))
        .with_scope(SessionScope::User);
    let a = manager.session::<String>(SessionKey {
        chat_id: 1,
        user_id: 7,
    });
    let b = manager.session::<String>(SessionKey {
        chat_id: 2,
        user_id: 7,
    });
    a.set_state("shared".into()).await.unwrap();
    assert_eq!(b.state().await.unwrap(), Some("shared".into()));
}
#[cfg(feature = "fsm")]
#[tokio::test]
async fn global_user_session_can_be_read_from_an_inline_callback_without_chat() {
    use nyagram::fsm::SessionScope;
    let app = Nyagram::new(Bot::new("1:test").unwrap())
        .session_scope(SessionScope::User)
        .handler(Handler::callback("global", |ctx| async move {
            let session = ctx.session::<String>()?;
            session.set_state("inline".into()).await?;
            assert_eq!(session.state().await?, Some("inline".into()));
            Ok(())
        }))
        .build()
        .unwrap();
    let update=serde_json::from_value(json!({"update_id":1,"callback_query":{"chat_instance":"test-chat","id":"q","from":{"id":1,"is_bot":false,"first_name":"A"},"inline_message_id":"inline","data":"global"}})).unwrap();
    assert!(app.dispatch(update).await.unwrap());
}
