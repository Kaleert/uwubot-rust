#![cfg(feature = "redis")]
use nyagram::prelude::*;
use std::time::Duration;
#[tokio::test]
#[ignore = "requires an isolated Redis; run tools/test_redis.py"]
async fn redis_cas_ttl_and_revision_survive_delete_and_multiple_clients() {
    let url = std::env::var("NYAGRAM_TEST_REDIS_URL").expect("isolated Redis URL");
    let namespace = format!("test_{}", std::process::id());
    let a = RedisSessionStore::connect(&url, &namespace).await.unwrap();
    let b = RedisSessionStore::connect(&url, &namespace).await.unwrap();
    let key = SessionKey {
        chat_id: 1,
        user_id: 2,
    };
    let value = StoredSession::default();
    let ttl = Duration::from_secs(60);
    assert!(a
        .compare_exchange(key, None, Some(value.clone()), ttl)
        .await
        .unwrap());
    let first = a.load(key).await.unwrap().unwrap();
    assert!(!b
        .compare_exchange(key, None, Some(value.clone()), ttl)
        .await
        .unwrap());
    let (x, y) = tokio::join!(
        a.compare_exchange(key, Some(first.version), Some(value.clone()), ttl),
        b.compare_exchange(key, Some(first.version), Some(value.clone()), ttl)
    );
    assert_ne!(x.unwrap(), y.unwrap());
    let next = a.load(key).await.unwrap().unwrap();
    assert!(next.version > first.version);
    assert!(b
        .compare_exchange(key, Some(next.version), None, ttl)
        .await
        .unwrap());
    assert!(a
        .compare_exchange(key, None, Some(value.clone()), Duration::from_millis(20))
        .await
        .unwrap());
    let recreated = a.load(key).await.unwrap().unwrap();
    assert!(recreated.version > next.version);
    assert!(!a
        .compare_exchange(key, Some(first.version), Some(value.clone()), ttl)
        .await
        .unwrap());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(a.load(key).await.unwrap().is_none());
    assert!(b
        .compare_exchange(key, None, Some(value), ttl)
        .await
        .unwrap());
    assert!(b.load(key).await.unwrap().unwrap().version > recreated.version);
}
#[tokio::test]
#[ignore = "requires an isolated Redis; run tools/test_redis.py"]
async fn redis_ttl_overflow_preserves_the_session_and_revision() {
    let url = std::env::var("NYAGRAM_TEST_REDIS_URL").unwrap();
    let store = RedisSessionStore::connect(&url, "expiration_overflow")
        .await
        .unwrap();
    let key = SessionKey {
        chat_id: 1,
        user_id: 2,
    };
    let value = StoredSession {
        state: Some(serde_json::json!("kept")),
        ..StoredSession::default()
    };
    let too_long = Duration::from_millis(i64::MAX as u64);
    let long_but_valid = Duration::from_millis(9_000_000_000_000_000_000);

    assert!(store
        .compare_exchange(key, None, Some(value.clone()), too_long)
        .await
        .is_err());
    assert!(store.load(key).await.unwrap().is_none());
    assert!(store
        .compare_exchange(key, None, Some(value.clone()), long_but_valid)
        .await
        .unwrap());
    let before = store.load(key).await.unwrap().unwrap();
    assert_eq!(before.version, 1);
    assert!(store
        .compare_exchange(
            key,
            Some(before.version),
            Some(StoredSession::default()),
            too_long
        )
        .await
        .is_err());
    let after = store.load(key).await.unwrap().unwrap();
    assert_eq!(after.version, before.version);
    assert_eq!(after.session.state, value.state);
}

#[tokio::test]
#[ignore = "requires an isolated Redis; run tools/test_redis.py"]
async fn redis_polling_offsets_are_shared_and_isolated_by_namespace() {
    use nyagram::repository::{BotStateRepository, RedisBotStateRepository};
    let url = std::env::var("NYAGRAM_TEST_REDIS_URL").unwrap();
    let a = RedisBotStateRepository::connect(&url, "offset_a")
        .await
        .unwrap();
    let b = RedisBotStateRepository::connect(&url, "offset_a")
        .await
        .unwrap();
    let other = RedisBotStateRepository::connect(&url, "offset_b")
        .await
        .unwrap();
    assert_eq!(a.load().await.unwrap(), None);
    a.save(42).await.unwrap();
    assert_eq!(b.load().await.unwrap(), Some(42));
    assert_eq!(other.load().await.unwrap(), None);
}
