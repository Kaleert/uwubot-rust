#![cfg(feature = "sqlite")]
use nyagram::prelude::*;
use rusqlite::Connection;
use serde_json::json;
use std::time::Duration;
use tempfile::TempDir;

fn key(chat_id: i64) -> SessionKey {
    SessionKey {
        chat_id,
        user_id: 7,
    }
}
fn value(n: u64) -> StoredSession {
    StoredSession {
        state: Some(json!(n)),
        ..Default::default()
    }
}
fn ttl() -> Duration {
    Duration::from_secs(3600)
}

#[tokio::test]
async fn sessions_and_unicode_data_survive_reopening_the_database() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    {
        let manager = SessionManager::new(SqliteSessionStore::open(&path).await.unwrap(), ttl());
        let session = manager.session::<u64>(key(1));
        session.set_state(42).await.unwrap();
        session.set_data("name", "Вася 🦀").await.unwrap();
    }
    {
        let manager = SessionManager::new(SqliteSessionStore::open(&path).await.unwrap(), ttl());
        let session = manager.session::<u64>(key(1));
        assert_eq!(session.state().await.unwrap(), Some(42));
        assert_eq!(
            session.data::<String>("name").await.unwrap().as_deref(),
            Some("Вася 🦀")
        );
        session.clear().await.unwrap();
    }
    assert!(SqliteSessionStore::open(&path)
        .await
        .unwrap()
        .load(key(1))
        .await
        .unwrap()
        .is_none());
}
#[tokio::test]
async fn independent_connections_do_not_lose_concurrent_updates() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    let first = SessionManager::new(SqliteSessionStore::open(&path).await.unwrap(), ttl());
    let second = SessionManager::new(SqliteSessionStore::open(&path).await.unwrap(), ttl());
    let mut tasks = Vec::new();
    for n in 0..40 {
        let session = if n % 2 == 0 {
            first.session::<u64>(key(1))
        } else {
            second.session::<u64>(key(1))
        };
        tasks.push(tokio::spawn(async move {
            session.update(|v| v.unwrap_or(0) + 1).await.unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(
        first.session::<u64>(key(1)).state().await.unwrap(),
        Some(40)
    );
}
#[tokio::test]
async fn stale_versions_are_rejected_after_delete_recreate_and_reopen() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    let original = {
        let store = SqliteSessionStore::open(&path).await.unwrap();
        assert!(store
            .compare_exchange(key(1), None, Some(value(1)), ttl())
            .await
            .unwrap());
        let snapshot = store.load(key(1)).await.unwrap().unwrap();
        assert!(store
            .compare_exchange(key(1), Some(snapshot.version), None, ttl())
            .await
            .unwrap());
        snapshot
    };
    let store = SqliteSessionStore::open(&path).await.unwrap();
    assert!(store
        .compare_exchange(key(1), None, Some(value(2)), ttl())
        .await
        .unwrap());
    assert!(!store
        .compare_exchange(key(1), Some(original.version), Some(value(99)), ttl())
        .await
        .unwrap());
    assert!(!store
        .compare_exchange(key(1), Some(u64::MAX), Some(value(99)), ttl())
        .await
        .unwrap());
    let current = store.load(key(1)).await.unwrap().unwrap();
    assert!(current.version > original.version);
    assert_eq!(current.session, value(2));
}
#[tokio::test]
async fn expired_records_are_absent_and_new_versions_prevent_aba() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    let store = SqliteSessionStore::open(&path).await.unwrap();
    store
        .compare_exchange(key(1), None, Some(value(1)), ttl())
        .await
        .unwrap();
    let original = store.load(key(1)).await.unwrap().unwrap();
    Connection::open(&path)
        .unwrap()
        .execute("UPDATE nyagram_sessions SET expires_at_ms = 0", [])
        .unwrap();
    assert!(store.load(key(1)).await.unwrap().is_none());
    assert!(!store
        .compare_exchange(key(1), Some(original.version), Some(value(2)), ttl())
        .await
        .unwrap());
    assert!(store
        .compare_exchange(key(1), None, Some(value(3)), ttl())
        .await
        .unwrap());
    assert!(store.load(key(1)).await.unwrap().unwrap().version > original.version);
}
#[tokio::test]
async fn failed_cas_does_not_extend_ttl_or_change_payload() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    let store = SqliteSessionStore::open(&path).await.unwrap();
    store
        .compare_exchange(key(1), None, Some(value(1)), ttl())
        .await
        .unwrap();
    let snapshot = store.load(key(1)).await.unwrap().unwrap();
    let connection = Connection::open(&path).unwrap();
    let before: i64 = connection
        .query_row("SELECT expires_at_ms FROM nyagram_sessions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert!(!store
        .compare_exchange(
            key(1),
            Some(snapshot.version + 1),
            Some(value(99)),
            Duration::from_secs(86400)
        )
        .await
        .unwrap());
    let after: i64 = connection
        .query_row("SELECT expires_at_ms FROM nyagram_sessions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(store.load(key(1)).await.unwrap().unwrap().session, value(1));
}
#[tokio::test]
async fn overflow_rolls_back_without_consuming_a_revision_or_overwriting_data() {
    let store = SqliteSessionStore::open_in_memory().await.unwrap();
    store
        .compare_exchange(key(1), None, Some(value(1)), ttl())
        .await
        .unwrap();
    let snapshot = store.load(key(1)).await.unwrap().unwrap();
    assert!(store
        .compare_exchange(
            key(1),
            Some(snapshot.version),
            Some(value(2)),
            Duration::MAX
        )
        .await
        .is_err());
    let current = store.load(key(1)).await.unwrap().unwrap();
    assert_eq!(current.version, snapshot.version);
    assert_eq!(current.session, snapshot.session);
}
#[tokio::test]
async fn pruning_and_deleting_preserve_other_chat_sessions() {
    let store = SqliteSessionStore::open_in_memory().await.unwrap();
    store
        .compare_exchange(key(1), None, Some(value(1)), Duration::ZERO)
        .await
        .unwrap();
    store
        .compare_exchange(key(2), None, Some(value(2)), ttl())
        .await
        .unwrap();
    assert_eq!(store.prune().await.unwrap(), 1);
    assert_eq!(store.prune().await.unwrap(), 0);
    assert_eq!(store.load(key(2)).await.unwrap().unwrap().session, value(2));
}
#[tokio::test]
async fn corrupt_payload_and_incompatible_schema_are_explicit_errors() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    {
        let store = SqliteSessionStore::open(&path).await.unwrap();
        store
            .compare_exchange(key(1), None, Some(value(1)), ttl())
            .await
            .unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .execute("UPDATE nyagram_sessions SET payload = 'invalid JSON'", [])
            .unwrap();
        assert!(matches!(store.load(key(1)).await, Err(Error::Session(_))));
        connection
            .execute("UPDATE nyagram_session_meta SET schema_version = 99", [])
            .unwrap();
    }
    assert!(SqliteSessionStore::open(&path).await.is_err());
    assert_eq!(
        Connection::open(&path)
            .unwrap()
            .query_row(
                "SELECT schema_version FROM nyagram_session_meta",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
        99
    );
}
#[tokio::test]
async fn waiting_for_sqlite_write_lock_does_not_block_tokio_timers() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    let store = SqliteSessionStore::open(&path).await.unwrap();
    let mut blocker = Connection::open(&path).unwrap();
    let transaction = blocker
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    let write = tokio::spawn(store.compare_exchange(key(1), None, Some(value(1)), ttl()));
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(!write.is_finished());
    transaction.rollback().unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(3), write)
        .await
        .unwrap()
        .unwrap()
        .unwrap());
}
#[tokio::test]
async fn invalid_database_file_is_not_overwritten() {
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("invalid.sqlite");
    std::fs::write(&path, b"not a sqlite database").unwrap();
    assert!(SqliteSessionStore::open(&path).await.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"not a sqlite database");
}

#[tokio::test]
async fn dispatcher_resumes_state_routing_after_reopening_the_database() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("sessions.sqlite");
    let message = |text: &str| {
        serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":1,"type":"private"},"from":{"id":7,"is_bot":false,"first_name":"User"},"text":text}})).unwrap()
    };
    {
        let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
            .session_store(SqliteSessionStore::open(&path).await.unwrap(), ttl())
            .handler(Handler::command("/begin", |ctx| async move {
                ctx.session::<u64>()?.set_state(17).await
            }))
            .build()
            .unwrap();
        dispatcher.dispatch(message("/begin")).await.unwrap();
    }
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .session_store(SqliteSessionStore::open(&path).await.unwrap(), ttl())
        .handler(Handler::state(17_u64, move |ctx| {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                ctx.session::<u64>()?.set_state(18).await
            }
        }))
        .build()
        .unwrap();
    assert!(dispatcher.dispatch(message("continued")).await.unwrap());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!dispatcher.dispatch(message("finished")).await.unwrap());
}
