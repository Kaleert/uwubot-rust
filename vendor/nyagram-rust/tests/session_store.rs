#![cfg(feature = "fsm")]
use nyagram::prelude::*;
use serde_json::json;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

fn key() -> SessionKey {
    SessionKey {
        chat_id: 10,
        user_id: 20,
    }
}
#[tokio::test]
async fn store_compare_exchange_prevents_lost_updates_and_aba_after_deletion() {
    let store = MemorySessions::default();
    let ttl = Duration::from_secs(60);
    let value = StoredSession {
        state: Some(json!(1)),
        ..Default::default()
    };
    assert!(store
        .compare_exchange(key(), None, Some(value.clone()), ttl)
        .await
        .unwrap());
    let first = store.load(key()).await.unwrap().unwrap();
    assert!(!store
        .compare_exchange(key(), None, Some(value.clone()), ttl)
        .await
        .unwrap());
    assert!(store
        .compare_exchange(key(), Some(first.version), None, ttl)
        .await
        .unwrap());
    assert!(store
        .compare_exchange(key(), None, Some(value.clone()), ttl)
        .await
        .unwrap());
    let recreated = store.load(key()).await.unwrap().unwrap();
    assert_ne!(first.version, recreated.version);
    assert!(!store
        .compare_exchange(key(), Some(first.version), Some(value), ttl)
        .await
        .unwrap());
    assert_eq!(
        store.load(key()).await.unwrap().unwrap().version,
        recreated.version
    );
}
#[tokio::test]
async fn ttl_expiration_and_pruning_follow_store_contract() {
    let store = MemorySessions::default();
    assert!(store
        .compare_exchange(key(), None, Some(StoredSession::default()), Duration::ZERO)
        .await
        .unwrap());
    assert!(store.load(key()).await.unwrap().is_none());
    assert!(store
        .compare_exchange(key(), None, Some(StoredSession::default()), Duration::ZERO)
        .await
        .unwrap());
    assert_eq!(SessionStore::prune(&store).await.unwrap(), 1);
}
#[tokio::test]
async fn separate_managers_share_atomic_updates_through_the_store() {
    let store = MemorySessions::default();
    let first = SessionManager::new(store.clone(), Duration::from_secs(60));
    let second = SessionManager::new(store, Duration::from_secs(60));
    let mut tasks = Vec::new();
    for index in 0..60 {
        let session = if index % 2 == 0 {
            first.session::<u64>(key())
        } else {
            second.session::<u64>(key())
        };
        tasks.push(tokio::spawn(async move {
            session.update(|n| n.unwrap_or(0) + 1).await.unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    assert_eq!(first.session::<u64>(key()).state().await.unwrap(), Some(60));
    second.session::<u64>(key()).clear().await.unwrap();
    assert_eq!(first.session::<u64>(key()).state().await.unwrap(), None);
}
#[derive(Clone)]
struct ConflictingStore {
    inner: MemorySessions,
    failures: Arc<AtomicUsize>,
}
impl SessionStore for ConflictingStore {
    fn load(&self, key: SessionKey) -> nyagram::BoxFuture<Result<Option<SessionSnapshot>>> {
        self.inner.load(key)
    }
    fn compare_exchange(
        &self,
        key: SessionKey,
        expected: Option<u64>,
        value: Option<StoredSession>,
        ttl: Duration,
    ) -> nyagram::BoxFuture<Result<bool>> {
        if self.failures.fetch_add(1, Ordering::SeqCst) == 0 {
            Box::pin(async { Ok(false) })
        } else {
            self.inner.compare_exchange(key, expected, value, ttl)
        }
    }
}
#[tokio::test]
async fn manager_retries_compare_exchange_conflicts() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let manager = SessionManager::new(
        ConflictingStore {
            inner: MemorySessions::default(),
            failures: attempts.clone(),
        },
        Duration::from_secs(60),
    );
    let session = manager.session::<u64>(key());
    session.update(|n| n.unwrap_or(0) + 1).await.unwrap();
    assert_eq!(session.state().await.unwrap(), Some(1));
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}
#[derive(Clone)]
struct FailingStore;
impl SessionStore for FailingStore {
    fn load(&self, _: SessionKey) -> nyagram::BoxFuture<Result<Option<SessionSnapshot>>> {
        Box::pin(async { Err(Error::Session("store unavailable".into())) })
    }
    fn compare_exchange(
        &self,
        _: SessionKey,
        _: Option<u64>,
        _: Option<StoredSession>,
        _: Duration,
    ) -> nyagram::BoxFuture<Result<bool>> {
        Box::pin(async { Err(Error::Session("store unavailable".into())) })
    }
}
#[tokio::test]
async fn storage_errors_propagate_including_clear_and_state_routing() {
    let session = SessionManager::new(FailingStore, Duration::from_secs(60)).session::<u64>(key());
    assert!(session.state().await.is_err());
    assert!(session.clear().await.is_err());
    assert!(session.set_state(1).await.is_err());
    let update = serde_json::from_value(json!({"update_id":1,"message":{"message_id":1,"date":1,"chat":{"id":10,"type":"private"},"from":{"id":20,"is_bot":false,"first_name":"Test"},"text":"hello"}})).unwrap();
    let dispatcher = Nyagram::new(Bot::new("1:test").unwrap())
        .session_store(FailingStore, Duration::from_secs(60))
        .build()
        .unwrap();
    assert!(matches!(
        dispatcher.dispatch(update).await,
        Err(Error::Session(_))
    ));
}
#[test]
fn zero_session_ttl_is_rejected_at_registration() {
    assert!(Nyagram::new(Bot::new("1:test").unwrap())
        .session_store(MemorySessions::default(), Duration::ZERO)
        .build()
        .is_err());
}
