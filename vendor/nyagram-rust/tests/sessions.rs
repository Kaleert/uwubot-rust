#![cfg(all(feature = "macros", feature = "fsm"))]
use nyagram::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
enum Step {
    Name,
    Age,
}
#[derive(Clone, Default)]
struct Seen(Arc<Mutex<Vec<String>>>);
#[command("/start")]
async fn start(session: Session<Step>) -> Result<()> {
    session.set_state(Step::Name).await
}
#[state(Step::Name)]
async fn name(ctx: Context, session: Session<Step>) -> Result<()> {
    session.set_data("name", ctx.text().unwrap()).await?;
    session.set_state(Step::Age).await
}
#[state(Step::Age)]
async fn age(seen: State<Seen>, session: Session<Step>) -> Result<()> {
    let name: String = session.data("name").await?.unwrap();
    seen.0 .0.lock().unwrap().push(name);
    session.clear().await?;
    Ok(())
}
fn update(id: i64, user: i64, chat: i64, text: &str) -> Update {
    serde_json::from_value(json!({"update_id":id,"message":{"message_id":id,"date":1,"chat":{"id":chat,"type":"group"},"from":{"id":user,"first_name":"test","is_bot":false},"text":text}})).unwrap()
}
#[tokio::test]
async fn typed_dialogue_is_scoped_by_chat_and_user() {
    let seen = Seen::default();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .state(seen.clone())
        .command(start)
        .command(name)
        .command(age)
        .build()
        .unwrap();
    dispatcher
        .dispatch(update(1, 1, 10, "/start"))
        .await
        .unwrap();
    assert!(!dispatcher
        .dispatch(update(2, 2, 10, "other user"))
        .await
        .unwrap());
    assert!(!dispatcher
        .dispatch(update(3, 1, 20, "other chat"))
        .await
        .unwrap());
    dispatcher
        .dispatch(update(4, 1, 10, "Alice"))
        .await
        .unwrap();
    dispatcher.dispatch(update(5, 1, 10, "20")).await.unwrap();
    assert_eq!(*seen.0.lock().unwrap(), ["Alice"]);
    assert!(!dispatcher
        .dispatch(update(6, 1, 10, "finished"))
        .await
        .unwrap());
}
#[tokio::test]
async fn expired_sessions_are_removed() {
    let sessions = MemorySessions::new(Duration::from_millis(5));
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .sessions(sessions.clone())
        .command(start)
        .command(name)
        .build()
        .unwrap();
    dispatcher
        .dispatch(update(1, 1, 10, "/start"))
        .await
        .unwrap();
    assert_eq!(sessions.len().await, 1);
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert!(!dispatcher
        .dispatch(update(2, 1, 10, "expired"))
        .await
        .unwrap());
    assert!(sessions.is_empty().await);
}
#[tokio::test]
async fn concurrent_updates_to_typed_state_are_atomic() {
    let total = Arc::new(Mutex::new(0));
    let output = total.clone();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .handler(Handler::command("/count", move |ctx| {
            let output = output.clone();
            async move {
                let session = ctx.session::<u64>()?;
                let mut tasks = Vec::new();
                for _ in 0..50 {
                    let session = session.clone();
                    tasks.push(tokio::spawn(async move {
                        session.update(|n| n.unwrap_or(0) + 1).await.unwrap();
                    }));
                }
                for task in tasks {
                    task.await.unwrap();
                }
                *output.lock().unwrap() = session.state().await?.unwrap();
                Ok(())
            }
        }))
        .build()
        .unwrap();
    dispatcher
        .dispatch(update(1, 1, 10, "/count"))
        .await
        .unwrap();
    assert_eq!(*total.lock().unwrap(), 50);
}
