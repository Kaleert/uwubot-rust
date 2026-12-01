use crate::*;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::Mutex;

/// Постоянные сессии. Работа SQLite выполняется на блокировочном пуле Tokio; клонированные ручки
/// разделяют соединение. Независимые ручки координируют транзакции SQLite.
#[derive(Clone)]
pub struct SqliteSessionStore {
    /// Подключение SQLite, защищённое для совместного доступа.
    connection: Arc<Mutex<Connection>>,
}
/// Преобразует ошибку драйвера SQLite в ошибку хранилища.
///
/// # Параметры
///
/// - `error` — ошибка, которую обрабатывает или преобразует метод.
///
/// # Возвращаемое значение
///
/// Ошибка хранилища, сформированная из ошибки драйвера.
fn storage(error: impl std::fmt::Display) -> Error {
    Error::Session(format!("SQLite: {error}"))
}
/// Возвращает время Unix в миллисекундах для расчёта срока жизни сессии.
///
/// # Возвращаемое значение
///
/// Текущее время в миллисекундах с начала эпохи Unix.
fn now_ms() -> Result<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(storage)?
        .as_millis()
        .try_into()
        .map_err(storage)
}
impl SqliteSessionStore {
    /// Открывает или создает файл базы данных и инициализирует таблицы сеансов.
    ///
    /// # Параметры
    ///
    /// - `path` — путь к файлу базы SQLite.
    ///
    /// # Возвращаемое значение
    ///
    /// Хранилище сессий с открытой и инициализированной базой SQLite.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_owned();
        Self::connect(move || Connection::open(path)).await
    }
    /// Открывает изолированный в памяти магазин SQLite, совместно используемый клонами этой ручки.
    ///
    /// # Возвращаемое значение
    ///
    /// Хранилище сессий с открытой и инициализированной базой SQLite.
    pub async fn open_in_memory() -> Result<Self> {
        Self::connect(Connection::open_in_memory).await
    }
    /// Открывает SQLite и инициализирует таблицу сессий.
    ///
    /// # Параметры
    ///
    /// - `open` — функция, открывающая подключение SQLite.
    ///
    /// # Возвращаемое значение
    ///
    /// Хранилище сессий с открытой и инициализированной базой SQLite.
    async fn connect(
        open: impl FnOnce() -> rusqlite::Result<Connection> + Send + 'static,
    ) -> Result<Self> {
        let connection = tokio::task::spawn_blocking(move || {
            let mut connection = open().map_err(storage)?;
            connection.busy_timeout(Duration::from_secs(5)).map_err(storage)?;
            connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;").map_err(storage)?;
            let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(storage)?;
            transaction.execute_batch(
                "CREATE TABLE IF NOT EXISTS nyagram_session_meta (
                    id INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version INTEGER NOT NULL,
                    revision INTEGER NOT NULL CHECK (revision >= 0)
                 );
                 INSERT OR IGNORE INTO nyagram_session_meta VALUES (1, 1, 0);
                 CREATE TABLE IF NOT EXISTS nyagram_sessions (
                    chat_id INTEGER NOT NULL,
                    user_id INTEGER NOT NULL,
                    revision INTEGER NOT NULL CHECK (revision > 0),
                    payload TEXT NOT NULL,
                    expires_at_ms INTEGER NOT NULL,
                    PRIMARY KEY (chat_id, user_id)
                 );
                 CREATE INDEX IF NOT EXISTS nyagram_sessions_expiry ON nyagram_sessions(expires_at_ms);"
            ).map_err(storage)?;
            let version: i64 = transaction.query_row("SELECT schema_version FROM nyagram_session_meta WHERE id = 1", [], |row| row.get(0)).map_err(storage)?;
            if version != 1 { return Err(storage("unsupported session schema version")); }
            transaction.commit().map_err(storage)?;
            Ok(connection)
        }).await.map_err(|e| Error::Task(e.to_string()))??;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }
    /// Выполняет операцию с SQLite вне рабочих потоков асинхронной среды.
    ///
    /// # Параметры
    ///
    /// - `action` — функция, выполняющая синхронную операцию через подключение SQLite.
    ///
    /// # Возвращаемое значение
    ///
    /// Результат операции, выполненной на отдельном блокирующем потоке.
    pub(crate) async fn run<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        // Acquire asynchronously before entering the blocking pool: queued operations
        // do not occupy blocking worker threads while waiting for this connection.
        let mut connection = self.connection.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || action(&mut connection))
            .await
            .map_err(|e| Error::Task(e.to_string()))?
    }
}
impl SessionStore for SqliteSessionStore {
    fn load(&self, key: SessionKey) -> BoxFuture<Result<Option<SessionSnapshot>>> {
        let store = self.clone();
        Box::pin(async move {
            store.run(move |connection| {
                let row: Option<(i64, String)> = connection.query_row(
                    "SELECT revision, payload FROM nyagram_sessions WHERE chat_id = ?1 AND user_id = ?2 AND expires_at_ms > ?3",
                    params![key.chat_id, key.user_id, now_ms()?], |row| Ok((row.get(0)?, row.get(1)?))
                ).optional().map_err(storage)?;
                row.map(|(version, payload)| Ok(SessionSnapshot { version: version.try_into().map_err(storage)?, session: serde_json::from_str(&payload).map_err(storage)? })).transpose()
            }).await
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
            let payload = replacement
                .map(|session| serde_json::to_string(&session))
                .transpose()
                .map_err(storage)?;
            store.run(move |connection| {
                let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate).map_err(storage)?;
                let now = now_ms()?;
                transaction.execute("DELETE FROM nyagram_sessions WHERE chat_id = ?1 AND user_id = ?2 AND expires_at_ms <= ?3", params![key.chat_id, key.user_id, now]).map_err(storage)?;
                let current: Option<i64> = transaction.query_row("SELECT revision FROM nyagram_sessions WHERE chat_id = ?1 AND user_id = ?2", params![key.chat_id, key.user_id], |row| row.get(0)).optional().map_err(storage)?;
                let current: Option<u64> = current.map(u64::try_from).transpose().map_err(storage)?;
                if current != expected { return Ok(false); }
                if let Some(payload) = payload {
                    let millis: i64 = ttl.as_nanos().div_ceil(1_000_000).try_into().map_err(storage)?;
                    let expires = now.checked_add(millis).ok_or_else(|| storage("TTL overflow"))?;
                    let revision: i64 = transaction.query_row("SELECT revision FROM nyagram_session_meta WHERE id = 1", [], |row| row.get(0)).map_err(storage)?;
                    let revision = revision.checked_add(1).ok_or_else(|| storage("session version overflow"))?;
                    transaction.execute("UPDATE nyagram_session_meta SET revision = ?1 WHERE id = 1", [revision]).map_err(storage)?;
                    transaction.execute(
                        "INSERT INTO nyagram_sessions (chat_id, user_id, revision, payload, expires_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)
                         ON CONFLICT(chat_id, user_id) DO UPDATE SET revision = excluded.revision, payload = excluded.payload, expires_at_ms = excluded.expires_at_ms",
                        params![key.chat_id, key.user_id, revision, payload, expires]
                    ).map_err(storage)?;
                } else {
                    transaction.execute("DELETE FROM nyagram_sessions WHERE chat_id = ?1 AND user_id = ?2", params![key.chat_id, key.user_id]).map_err(storage)?;
                }
                transaction.commit().map_err(storage)?;
                Ok(true)
            }).await
        })
    }
    fn prune(&self) -> BoxFuture<Result<usize>> {
        let store = self.clone();
        Box::pin(async move {
            store
                .run(|connection| {
                    connection
                        .execute(
                            "DELETE FROM nyagram_sessions WHERE expires_at_ms <= ?1",
                            [now_ms()?],
                        )
                        .map_err(storage)
                })
                .await
        })
    }
}
