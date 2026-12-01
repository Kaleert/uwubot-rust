use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc, time::Duration};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
/// Сериализуемое состояние и данные одной сессии.
pub struct StoredSession {
    /// Текущее состояние FSM в JSON, если оно установлено.
    pub state: Option<Value>,
    /// Именованные данные сессии приложения.
    pub data: HashMap<String, Value>,
}
#[derive(Debug, Clone)]
/// Состояние сессии и версия, по которой выполняются условные записи.
pub struct SessionSnapshot {
    /// Уникальная версия снимка.
    pub version: u64,
    /// Состояние и данные, загруженные в этой версии.
    pub session: StoredSession,
}

/// Хранилище сессий с атомарной записью по версии.
///
/// Истёкшая сессия считается отсутствующей. Версии остаются уникальными после удаления
/// или истечения срока жизни. При несовпадении версии данные и TTL сохраняются.
pub trait SessionStore: Send + Sync + 'static {
    /// Загружает действующую запись и её версию.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии, которую нужно прочитать.
    ///
    /// # Возвращаемое значение
    ///
    /// Снимок действующей записи либо `None` при её отсутствии.
    fn load(&self, key: SessionKey) -> BoxFuture<Result<Option<SessionSnapshot>>>;
    /// Атомарно меняет запись при совпадении ожидаемой версии.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии.
    /// - `expected` — ожидаемая версия. `None` соответствует отсутствующей или истёкшей записи.
    /// - `replacement` — новое состояние и данные. `None` удаляет запись.
    /// - `ttl` — срок жизни новой записи.
    ///
    /// # Возвращаемое значение
    ///
    /// `true`, если изменение принято, и `false`, если версия изменилась.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку хранилища, сериализации или вычисления срока жизни.
    fn compare_exchange(
        &self,
        key: SessionKey,
        expected: Option<u64>,
        replacement: Option<StoredSession>,
        ttl: Duration,
    ) -> BoxFuture<Result<bool>>;
    /// Удаляет истёкшие записи, если хранилище требует явной очистки.
    ///
    /// # Возвращаемое значение
    ///
    /// Число удалённых записей.
    fn prune(&self) -> BoxFuture<Result<usize>> {
        Box::pin(async { Ok(0) })
    }
}
impl<S: SessionStore + ?Sized> SessionStore for Arc<S> {
    fn load(&self, key: SessionKey) -> BoxFuture<Result<Option<SessionSnapshot>>> {
        (**self).load(key)
    }
    fn compare_exchange(
        &self,
        key: SessionKey,
        expected: Option<u64>,
        replacement: Option<StoredSession>,
        ttl: Duration,
    ) -> BoxFuture<Result<bool>> {
        (**self).compare_exchange(key, expected, replacement, ttl)
    }
    fn prune(&self) -> BoxFuture<Result<usize>> {
        (**self).prune()
    }
}
