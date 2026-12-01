use crate::*;
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
/// Снимок сессии с временем истечения.
struct Entry {
    /// Последнее сохранённое состояние и ревизия сессии.
    snapshot: SessionSnapshot,
    /// Момент, после которого снимок считается просроченным.
    expires: Instant,
}
#[derive(Default)]
/// Общие данные и счётчик ревизий хранилища в памяти.
struct Memory {
    /// Снимки сессий по ключам.
    entries: HashMap<SessionKey, Entry>,
    /// Счётчик ревизий для согласованного обновления.
    revision: u64,
}
/// Хранилище сессий в памяти процесса. Клоны используют общие записи и версии.
#[derive(Clone)]
pub struct MemorySessions {
    /// Общие данные, защищённые мьютексом.
    inner: Arc<Mutex<Memory>>,
    /// Срок хранения снимка после записи.
    ttl: Duration,
}
/// Имя, соответствующее адаптеру хранения в Java Nyagram.
pub type InMemorySessionStore = MemorySessions;
impl Default for MemorySessions {
    fn default() -> Self {
        Self::new(Duration::from_secs(1800))
    }
}
impl MemorySessions {
    /// Создаёт пустое хранилище с заданным TTL по умолчанию.
    ///
    /// # Параметры
    ///
    /// - `ttl` — срок хранения записи после сохранения.
    ///
    /// # Возвращаемое значение
    ///
    /// Пустое хранилище сессий в памяти с заданным сроком жизни.
    pub fn new(ttl: Duration) -> Self {
        Self {
            inner: Arc::default(),
            ttl,
        }
    }
    /// Возвращает TTL по умолчанию для сессий в этом хранилище.
    ///
    /// # Возвращаемое значение
    ///
    /// Срок жизни снимка сессии после записи.
    pub fn ttl(&self) -> Duration {
        self.ttl
    }
    /// Удаляет просроченные записи и восстанавливает избыточные мощности.
    pub async fn prune(&self) {
        let mut memory = self.inner.lock().await;
        memory
            .entries
            .retain(|_, entry| entry.expires > Instant::now());
        crate::util::compact_map(&mut memory.entries);
    }
    /// Считает сессии после удаления просроченных записей.
    ///
    /// # Возвращаемое значение
    ///
    /// Число действующих записей после очистки просроченных сессий.
    pub async fn len(&self) -> usize {
        self.prune().await;
        self.inner.lock().await.entries.len()
    }
    /// Проверяет наличие действующих сессий.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `true`, если после очистки просроченных записей сессий не осталось.
    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }
}
impl SessionStore for MemorySessions {
    fn load(&self, key: SessionKey) -> BoxFuture<Result<Option<SessionSnapshot>>> {
        let store = self.clone();
        Box::pin(async move {
            let mut memory = store.inner.lock().await;
            memory
                .entries
                .retain(|_, entry| entry.expires > Instant::now());
            crate::util::compact_map(&mut memory.entries);
            Ok(memory.entries.get(&key).map(|entry| entry.snapshot.clone()))
        })
    }
    fn compare_exchange(
        &self,
        key: SessionKey,
        expected: Option<u64>,
        replacement: Option<StoredSession>,
        ttl: Duration,
    ) -> BoxFuture<Result<bool>> {
        let store = self.clone();
        Box::pin(async move {
            let mut memory = store.inner.lock().await;
            let now = Instant::now();
            memory.entries.retain(|_, entry| entry.expires > now);
            crate::util::compact_map(&mut memory.entries);
            if memory.entries.get(&key).map(|entry| entry.snapshot.version) != expected {
                return Ok(false);
            }
            if let Some(session) = replacement {
                let expires = now
                    .checked_add(ttl)
                    .ok_or_else(|| Error::Session("TTL overflow".into()))?;
                let version = memory
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| Error::Session("session version overflow".into()))?;
                memory.revision = version;
                memory.entries.insert(
                    key,
                    Entry {
                        snapshot: SessionSnapshot { version, session },
                        expires,
                    },
                );
            } else {
                memory.entries.remove(&key);
                crate::util::compact_map(&mut memory.entries);
            }
            Ok(true)
        })
    }
    fn prune(&self) -> BoxFuture<Result<usize>> {
        let store = self.clone();
        Box::pin(async move {
            let mut memory = store.inner.lock().await;
            let before = memory.entries.len();
            memory
                .entries
                .retain(|_, entry| entry.expires > Instant::now());
            crate::util::compact_map(&mut memory.entries);
            Ok(before - memory.entries.len())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pruning_releases_burst_capacity_without_reusing_revisions() {
        let store = MemorySessions::default();
        let key = SessionKey {
            chat_id: 1,
            user_id: 1,
        };
        {
            let mut memory = store.inner.lock().await;
            memory.revision = 10_000;
            let expires = Instant::now();
            for user_id in 0..10_000 {
                memory.entries.insert(
                    SessionKey {
                        chat_id: 1,
                        user_id,
                    },
                    Entry {
                        snapshot: SessionSnapshot {
                            version: user_id as u64 + 1,
                            session: StoredSession::default(),
                        },
                        expires,
                    },
                );
            }
            assert!(memory.entries.capacity() >= 10_000);
        }
        assert_eq!(SessionStore::prune(&store).await.unwrap(), 10_000);
        assert_eq!(store.inner.lock().await.entries.capacity(), 0);
        assert!(store
            .compare_exchange(
                key,
                None,
                Some(StoredSession::default()),
                Duration::from_secs(60)
            )
            .await
            .unwrap());
        assert_eq!(store.load(key).await.unwrap().unwrap().version, 10_001);
    }
}
