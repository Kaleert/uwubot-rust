#![cfg(feature = "mariadb")]

use nyagram::{prelude::*, repository::BotStateRepository};
use serde_json::json;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn test_namespace(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("{prefix}_{nanos}")
}

#[tokio::test]
async fn mariadb_rejects_unsupported_urls_and_invalid_namespaces_before_connecting() {
    assert!(matches!(
        MariaDbSessionStore::connect("postgres://localhost/test", "bot").await,
        Err(Error::Configuration(_))
    ));
    assert!(matches!(
        MariaDbBotStateRepository::connect("mysql://localhost/test", "invalid key").await,
        Err(Error::Configuration(_))
    ));
}

#[tokio::test]
#[ignore = "requires an isolated database in NYAGRAM_TEST_MARIADB_URL"]
async fn mariadb_sessions_preserve_atomicity_ttl_and_revisions_across_connections() {
    let url = std::env::var("NYAGRAM_TEST_MARIADB_URL").unwrap();
    let namespace = test_namespace("sessions");
    let a = MariaDbSessionStore::connect(&url, &namespace)
        .await
        .unwrap();
    let b = MariaDbSessionStore::connect(&url, &namespace)
        .await
        .unwrap();
    let other = MariaDbSessionStore::connect(&url, &format!("{namespace}_other"))
        .await
        .unwrap();
    let key = SessionKey {
        chat_id: -42,
        user_id: 1,
    };
    let ttl = Duration::from_secs(60);
    let value = StoredSession {
        state: Some(json!("состояние")),
        ..StoredSession::default()
    };

    let (x, y) = tokio::join!(
        a.compare_exchange(key, None, Some(value.clone()), ttl),
        b.compare_exchange(key, None, Some(value.clone()), ttl)
    );
    assert_ne!(x.unwrap(), y.unwrap());
    assert!(other.load(key).await.unwrap().is_none());
    let first = b.load(key).await.unwrap().unwrap();
    assert_eq!(first.session.state, value.state);
    assert!(a
        .compare_exchange(
            key,
            Some(first.version),
            Some(StoredSession::default()),
            Duration::MAX
        )
        .await
        .is_err());
    let after = b.load(key).await.unwrap().unwrap();
    assert_eq!(after.version, first.version);
    assert_eq!(after.session.state, value.state);

    assert!(b
        .compare_exchange(key, Some(first.version), None, ttl)
        .await
        .unwrap());
    assert!(a
        .compare_exchange(key, None, Some(value.clone()), Duration::ZERO)
        .await
        .unwrap());
    assert!(a.load(key).await.unwrap().is_none());
    assert_eq!(a.prune().await.unwrap(), 1);
    assert!(b
        .compare_exchange(key, None, Some(value), ttl)
        .await
        .unwrap());
    let reopened = MariaDbSessionStore::connect(&url, &namespace)
        .await
        .unwrap();
    assert_eq!(
        reopened.load(key).await.unwrap().unwrap().version,
        first.version + 2
    );
}

#[tokio::test]
#[ignore = "requires an isolated database in NYAGRAM_TEST_MARIADB_URL"]
async fn mariadb_checkpoints_persist_and_are_isolated_by_namespace() {
    let url = std::env::var("NYAGRAM_TEST_MARIADB_URL").unwrap();
    let namespace = test_namespace("checkpoint");
    let a = MariaDbBotStateRepository::connect(&url, &namespace)
        .await
        .unwrap();
    assert_eq!(a.load().await.unwrap(), None);
    a.save(42).await.unwrap();
    a.save(43).await.unwrap();
    drop(a);
    let reopened = MariaDbBotStateRepository::connect(&url, &namespace)
        .await
        .unwrap();
    let other = MariaDbBotStateRepository::connect(&url, &format!("{namespace}_other"))
        .await
        .unwrap();
    assert_eq!(reopened.load().await.unwrap(), Some(43));
    assert_eq!(other.load().await.unwrap(), None);
}
