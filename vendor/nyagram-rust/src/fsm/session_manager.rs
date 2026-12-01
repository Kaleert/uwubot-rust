//! Типизированный доступ к состоянию и данным диалоговых сессий.

use crate::*;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::{marker::PhantomData, sync::Arc, time::Duration};

/// Ключ сессии до применения области хранения.
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct SessionKey {
    /// Идентификатор чата. При [`SessionScope::User`] используется только идентификатор пользователя.
    pub chat_id: i64,
    /// Идентификатор пользователя Telegram.
    pub user_id: i64,
}

/// Создаёт ссылки на сессии с общим хранилищем, TTL и областью ключей.
#[derive(Clone)]
pub struct SessionManager {
    /// Хранилище, разделяемое клонами менеджера.
    store: Arc<dyn SessionStore>,
    /// Срок жизни, применяемый при успешной записи.
    ttl: Duration,
    /// Правило формирования ключа сессии.
    scope: SessionScope,
}
impl Default for SessionManager {
    fn default() -> Self {
        let store = MemorySessions::default();
        let ttl = store.ttl();
        Self::new(store, ttl)
    }
}
impl SessionManager {
    /// Создаёт менеджер с областью [`SessionScope::UserInChat`].
    ///
    /// # Параметры
    ///
    /// - `store` — хранилище сессий.
    /// - `ttl` — срок жизни, задаваемый при каждой успешной записи.
    ///
    /// # Возвращаемое значение
    ///
    /// Менеджер для создания типизированных сессий.
    pub fn new(store: impl SessionStore, ttl: Duration) -> Self {
        Self {
            store: Arc::new(store),
            ttl,
            scope: SessionScope::UserInChat,
        }
    }
    /// Меняет правило формирования ключей для новых ссылок на сессии.
    ///
    /// # Параметры
    ///
    /// - `scope` — привязка сессии к пользователю или паре пользователь–чат.
    ///
    /// # Возвращаемое значение
    ///
    /// Менеджер с выбранным правилом формирования ключей.
    pub fn with_scope(mut self, scope: SessionScope) -> Self {
        self.scope = scope;
        self
    }
    /// Возвращает текущую область ключей.
    ///
    /// # Возвращаемое значение
    ///
    /// Действующее правило формирования ключей сессий.
    pub fn scope(&self) -> SessionScope {
        self.scope
    }
    /// Обнуляет идентификатор чата в ключе, если сессия привязана только к пользователю.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Ключ с исходным идентификатором чата или нулём для области пользователя.
    fn normalize(&self, mut key: SessionKey) -> SessionKey {
        if self.scope == SessionScope::User {
            key.chat_id = 0;
        }
        key
    }
    /// Создаёт типизированную ссылку на сессию без чтения из хранилища.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Типизированная ссылка на сессию с нормализованным ключом.
    pub fn session<T>(&self, key: SessionKey) -> Session<T> {
        Session::new(self.clone(), key)
    }
    /// Возвращает срок жизни, применяемый при успешной записи.
    ///
    /// # Возвращаемое значение
    ///
    /// Срок жизни снимка сессии после записи.
    pub fn ttl(&self) -> Duration {
        self.ttl
    }
    /// Удаляет истёкшие записи и возвращает их количество.
    ///
    /// # Возвращаемое значение
    ///
    /// Количество удалённых просроченных снимков, если хранилище поддерживает очистку.
    pub async fn prune(&self) -> Result<usize> {
        self.store.prune().await
    }
    /// Читает текущее состояние диалога из снимка сессии.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Состояние сессии в JSON или `None`, если состояние отсутствует.
    pub(crate) async fn state(&self, key: SessionKey) -> Result<Option<Value>> {
        Ok(self
            .store
            .load(self.normalize(key))
            .await?
            .and_then(|snapshot| snapshot.session.state))
    }
    /// Читает снимок, меняет его и сохраняет с проверкой ревизии.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии Telegram.
    /// - `change` — операция над снимком, заново применяемая при конфликте ревизий.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    async fn mutate(
        &self,
        key: SessionKey,
        change: impl Fn(&mut StoredSession) -> Result<()>,
    ) -> Result<()> {
        for _ in 0..128 {
            let snapshot = self.store.load(key).await?;
            let version = snapshot.as_ref().map(|snapshot| snapshot.version);
            let mut session = snapshot
                .map(|snapshot| snapshot.session)
                .unwrap_or_default();
            change(&mut session)?;
            if self
                .store
                .compare_exchange(key, version, Some(session), self.ttl)
                .await?
            {
                return Ok(());
            }
            tokio::task::yield_now().await;
        }
        Err(Error::Session(
            "too many concurrent session changes; retry the operation".into(),
        ))
    }
    /// Очищает состояние и сохранённые данные сессии.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    async fn clear(&self, key: SessionKey) -> Result<()> {
        for _ in 0..128 {
            let Some(snapshot) = self.store.load(key).await? else {
                return Ok(());
            };
            if self
                .store
                .compare_exchange(key, Some(snapshot.version), None, self.ttl)
                .await?
            {
                return Ok(());
            }
            tokio::task::yield_now().await;
        }
        Err(Error::Session(
            "too many concurrent session changes; retry the operation".into(),
        ))
    }
}
/// Ссылка на сессию с состоянием типа `T` и именованными данными в JSON.
pub struct Session<T> {
    /// Менеджер и общее хранилище.
    manager: SessionManager,
    /// Ключ сессии после применения области хранения.
    key: SessionKey,
    /// Тип состояния, используемый для сериализации и десериализации.
    marker: PhantomData<fn() -> T>,
}
impl<T> Clone for Session<T> {
    fn clone(&self) -> Self {
        Self::new(self.manager.clone(), self.key)
    }
}
impl<T> Session<T> {
    /// Привязывает типизированную ссылку на сессию к нормализованному ключу хранилища.
    ///
    /// # Параметры
    ///
    /// - `manager` — менеджер сессий, выполняющий чтение и запись.
    /// - `key` — ключ сессии Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Типизированная ссылка на сессию с нормализованным ключом.
    pub(crate) fn new(manager: SessionManager, key: SessionKey) -> Self {
        let key = manager.normalize(key);
        Self {
            manager,
            key,
            marker: PhantomData,
        }
    }
    /// Атомарно меняет состояние и данные сессии.
    ///
    /// # Параметры
    ///
    /// - `change` — замыкание, изменяющее снимок. При конфликте оно может запуститься повторно.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку замыкания, хранилища или исчерпания повторных попыток.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    pub async fn transaction(
        &self,
        change: impl Fn(&mut StoredSession) -> Result<()>,
    ) -> Result<()> {
        self.manager.mutate(self.key, change).await
    }
    /// Удаляет сохраненное состояние и данные. Очистка отсутствующего сеанса удаётся.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    pub async fn clear(&self) -> Result<()> {
        self.manager.clear(self.key).await
    }
    /// Сериализирует и сохраняет значение под заданным ключом данных, сохраняя состояние.
    ///
    /// # Параметры
    ///
    /// - `key` — имя поля данных в сессии.
    /// - `value` — сериализуемое значение для сохранения в сессии.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    pub async fn set_data(&self, key: &str, value: impl Serialize) -> Result<()> {
        let value = serde_json::to_value(value).map_err(|e| Error::Session(e.to_string()))?;
        self.manager
            .mutate(self.key, |session| {
                session.data.insert(key.into(), value.clone());
                Ok(())
            })
            .await
    }
    /// Считывает и десериализирует значение данных, возвращая `None` для отсутствующего ключа.
    ///
    /// # Параметры
    ///
    /// - `key` — имя поля данных в сессии.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение указанного поля в запрошенном типе либо `None`, если поле отсутствует.
    pub async fn data<V: DeserializeOwned>(&self, key: &str) -> Result<Option<V>> {
        self.manager
            .store
            .load(self.key)
            .await?
            .and_then(|snapshot| snapshot.session.data.get(key).cloned())
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| Error::Session(e.to_string()))
    }
}
impl<T: Serialize + DeserializeOwned> Session<T> {
    /// Начните новую сессию атомарно, заменив состояние и очистив старые данные. `set_state` меняет только
    /// состояние и сохраняет данные.
    ///
    /// # Параметры
    ///
    /// - `state` — значение состояния диалога.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    pub async fn start(&self, state: T) -> Result<()> {
        let state = serde_json::to_value(state).map_err(|e| Error::Session(e.to_string()))?;
        self.manager
            .mutate(self.key, |session| {
                session.state = Some(state.clone());
                session.data.clear();
                Ok(())
            })
            .await
    }
    /// Прочитывает и десериализирует активное состояние, если оно существует.
    ///
    /// # Возвращаемое значение
    ///
    /// Десериализованное состояние диалога либо `None`, если оно ещё не задано.
    pub async fn state(&self) -> Result<Option<T>> {
        self.manager
            .state(self.key)
            .await?
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| Error::Session(e.to_string()))
    }
    /// Заменяет активное состояние при сохранении ключевых данных сессии.
    ///
    /// # Параметры
    ///
    /// - `state` — значение состояния диалога.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    pub async fn set_state(&self, state: T) -> Result<()> {
        let state = serde_json::to_value(state).map_err(|e| Error::Session(e.to_string()))?;
        self.manager
            .mutate(self.key, |session| {
                session.state = Some(state.clone());
                Ok(())
            })
            .await
    }
    /// Атомарно вычисляет новое состояние с сохранением данных сессии.
    ///
    /// # Параметры
    ///
    /// - `change` — замыкание от предыдущего состояния. При конфликте оно может запуститься повторно.
    ///
    /// Выполняйте внешние действия после успешного завершения операции.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если изменение сессии сохранено.
    pub async fn update(&self, change: impl Fn(Option<T>) -> T) -> Result<()> {
        self.manager
            .mutate(self.key, |session| {
                let previous = session
                    .state
                    .clone()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| Error::Session(e.to_string()))?;
                session.state = Some(
                    serde_json::to_value(change(previous))
                        .map_err(|e| Error::Session(e.to_string()))?,
                );
                Ok(())
            })
            .await
    }
}

/// Определяет, следует ли сеанс пользователя за ними через чаты.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SessionScope {
    /// Разделяет один сеанс на пользователя во всех чатах.
    User,
    /// Сохраняет отдельный сеанс для каждого пользователя в каждом чате.
    #[default]
    UserInChat,
}
