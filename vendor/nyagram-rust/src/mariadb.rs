use crate::{repository::BotStateRepository, *};
use sqlx::{
    mysql::{MySqlConnectOptions, MySqlPoolOptions},
    MySqlPool,
};
use std::time::Duration;

/// SQL-выражение для получения текущего времени сервера в миллисекундах.
const SERVER_TIME_MS: &str = "CAST(UNIX_TIMESTAMP(CURRENT_TIMESTAMP(3)) * 1000 AS SIGNED)";

/// Преобразует ошибку драйвера MariaDB в ошибку хранилища.
///
/// # Параметры
///
/// - `error` — ошибка, которую обрабатывает или преобразует метод.
///
/// # Возвращаемое значение
///
/// Ошибка хранилища, сформированная из ошибки драйвера.
fn storage(error: impl std::fmt::Display) -> Error {
    Error::Session(format!("MariaDB: {error}"))
}

/// Создаёт пул подключений MariaDB из строки подключения.
///
/// # Параметры
///
/// - `url` — строка подключения к MariaDB.
/// - `namespace` — пространство имён для разделения записей разных ботов.
///
/// # Возвращаемое значение
///
/// Пул соединений с MariaDB для таблиц указанного пространства имён.
async fn connect(url: &str, namespace: &str) -> Result<MySqlPool> {
    if namespace.is_empty()
        || namespace.len() > 64
        || !namespace
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(Error::Configuration("invalid MariaDB namespace".into()));
    }
    let normalized;
    let url = if let Some(address) = url.strip_prefix("mariadb://") {
        normalized = format!("mysql://{address}");
        normalized.as_str()
    } else {
        url
    };
    if !url.starts_with("mysql://") {
        return Err(Error::Configuration(
            "expected a mysql:// or mariadb:// URL".into(),
        ));
    }
    let options: MySqlConnectOptions = url
        .parse()
        .map_err(|_| Error::Configuration("invalid MariaDB URL".into()))?;
    MySqlPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await
        .map_err(storage)
}

/// Хранилище сессий MariaDB/MySQL с транзакционными записями и сроком жизни.
#[derive(Clone)]
pub struct MariaDbSessionStore {
    /// Пул подключений к MariaDB для чтения и записи сессий.
    pool: MySqlPool,
    /// Пространство имён для разделения сессий разных приложений.
    namespace: String,
}

impl MariaDbSessionStore {
    /// Подключается к MariaDB/MySQL и создаёт необходимые таблицы.
    ///
    /// # Параметры
    ///
    /// - `url` — адрес базы со схемой `mysql://` или `mariadb://`.
    /// - `namespace` — пространство ключей бота из 1–64 ASCII-букв, цифр,
    ///   подчёркиваний или дефисов.
    ///
    /// # Возвращаемое значение
    ///
    /// Хранилище сессий с асинхронным пулом соединений.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку конфигурации, соединения или инициализации таблиц.
    pub async fn connect(url: &str, namespace: &str) -> Result<Self> {
        let pool = connect(url, namespace).await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS nyagram_mariadb_session_meta (
                namespace VARBINARY(64) PRIMARY KEY,
                revision BIGINT UNSIGNED NOT NULL
             ) ENGINE=InnoDB",
        )
        .execute(&pool)
        .await
        .map_err(storage)?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS nyagram_mariadb_sessions (
                namespace VARBINARY(64) NOT NULL,
                chat_id BIGINT NOT NULL,
                user_id BIGINT NOT NULL,
                revision BIGINT UNSIGNED NOT NULL,
                payload LONGBLOB NOT NULL,
                expires_at_ms BIGINT NOT NULL,
                PRIMARY KEY (namespace, chat_id, user_id),
                INDEX expires (namespace, expires_at_ms)
             ) ENGINE=InnoDB",
        )
        .execute(&pool)
        .await
        .map_err(storage)?;
        sqlx::query(
            "INSERT INTO nyagram_mariadb_session_meta (namespace, revision) VALUES (?, 0)
             ON DUPLICATE KEY UPDATE revision = revision",
        )
        .bind(namespace.as_bytes())
        .execute(&pool)
        .await
        .map_err(storage)?;
        Ok(Self {
            pool,
            namespace: namespace.to_owned(),
        })
    }
}

impl SessionStore for MariaDbSessionStore {
    fn load(&self, key: SessionKey) -> BoxFuture<Result<Option<SessionSnapshot>>> {
        let store = self.clone();
        Box::pin(async move {
            let query = format!(
                "SELECT revision, payload FROM nyagram_mariadb_sessions
                 WHERE namespace = ? AND chat_id = ? AND user_id = ?
                   AND expires_at_ms > {SERVER_TIME_MS}"
            );
            let row = sqlx::query_as::<_, (u64, Vec<u8>)>(&query)
                .bind(store.namespace.as_bytes())
                .bind(key.chat_id)
                .bind(key.user_id)
                .fetch_optional(&store.pool)
                .await
                .map_err(storage)?;
            row.map(|(version, payload)| {
                Ok(SessionSnapshot {
                    version,
                    session: serde_json::from_slice(&payload).map_err(storage)?,
                })
            })
            .transpose()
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
                .map(|session| serde_json::to_vec(&session))
                .transpose()
                .map_err(storage)?;
            let namespace = store.namespace.as_bytes();
            let mut transaction = store.pool.begin().await.map_err(storage)?;
            // The namespace row serializes writers even when a session does not exist.
            let revision: u64 = sqlx::query_scalar(
                "SELECT revision FROM nyagram_mariadb_session_meta WHERE namespace = ? FOR UPDATE",
            )
            .bind(namespace)
            .fetch_one(&mut *transaction)
            .await
            .map_err(storage)?;
            let now: i64 = sqlx::query_scalar(&format!("SELECT {SERVER_TIME_MS}"))
                .fetch_one(&mut *transaction)
                .await
                .map_err(storage)?;
            let current: Option<u64> = sqlx::query_scalar(
                "SELECT revision FROM nyagram_mariadb_sessions
                 WHERE namespace = ? AND chat_id = ? AND user_id = ? AND expires_at_ms > ?",
            )
            .bind(namespace)
            .bind(key.chat_id)
            .bind(key.user_id)
            .bind(now)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(storage)?;
            if current != expected {
                transaction.rollback().await.map_err(storage)?;
                return Ok(false);
            }

            if let Some(payload) = payload {
                let millis = i64::try_from(ttl.as_nanos().div_ceil(1_000_000)).map_err(storage)?;
                let expires = now
                    .checked_add(millis)
                    .ok_or_else(|| storage("TTL overflow"))?;
                let revision = revision
                    .checked_add(1)
                    .ok_or_else(|| storage("session version overflow"))?;
                sqlx::query(
                    "UPDATE nyagram_mariadb_session_meta SET revision = ? WHERE namespace = ?",
                )
                .bind(revision)
                .bind(namespace)
                .execute(&mut *transaction)
                .await
                .map_err(storage)?;
                sqlx::query(
                    "INSERT INTO nyagram_mariadb_sessions
                        (namespace, chat_id, user_id, revision, payload, expires_at_ms)
                     VALUES (?, ?, ?, ?, ?, ?)
                     ON DUPLICATE KEY UPDATE revision = ?, payload = ?, expires_at_ms = ?",
                )
                .bind(namespace)
                .bind(key.chat_id)
                .bind(key.user_id)
                .bind(revision)
                .bind(&payload)
                .bind(expires)
                .bind(revision)
                .bind(&payload)
                .bind(expires)
                .execute(&mut *transaction)
                .await
                .map_err(storage)?;
            } else {
                sqlx::query(
                    "DELETE FROM nyagram_mariadb_sessions
                     WHERE namespace = ? AND chat_id = ? AND user_id = ?",
                )
                .bind(namespace)
                .bind(key.chat_id)
                .bind(key.user_id)
                .execute(&mut *transaction)
                .await
                .map_err(storage)?;
            }
            transaction.commit().await.map_err(storage)?;
            Ok(true)
        })
    }

    fn prune(&self) -> BoxFuture<Result<usize>> {
        let store = self.clone();
        Box::pin(async move {
            let mut transaction = store.pool.begin().await.map_err(storage)?;
            sqlx::query_scalar::<_, u64>(
                "SELECT revision FROM nyagram_mariadb_session_meta WHERE namespace = ? FOR UPDATE",
            )
            .bind(store.namespace.as_bytes())
            .fetch_one(&mut *transaction)
            .await
            .map_err(storage)?;
            let query = format!(
                "DELETE FROM nyagram_mariadb_sessions
                 WHERE namespace = ? AND expires_at_ms <= {SERVER_TIME_MS}"
            );
            let result = sqlx::query(&query)
                .bind(store.namespace.as_bytes())
                .execute(&mut *transaction)
                .await
                .map_err(storage)?;
            transaction.commit().await.map_err(storage)?;
            result.rows_affected().try_into().map_err(storage)
        })
    }
}

/// Сохранённая позиция polling для бота в MariaDB/MySQL.
#[derive(Clone)]
pub struct MariaDbBotStateRepository {
    /// Пул подключений к MariaDB для работы с позицией обновлений.
    pool: MySqlPool,
    /// Пространство имён для разделения позиций обновлений разных ботов.
    namespace: String,
}

impl MariaDbBotStateRepository {
    /// Подключается к базе и создаёт таблицу для позиции polling.
    ///
    /// # Параметры
    ///
    /// - `url` — адрес базы со схемой `mysql://` или `mariadb://`.
    /// - `namespace` — ключ бота из 1–64 ASCII-букв, цифр, подчёркиваний или дефисов.
    ///
    /// # Возвращаемое значение
    ///
    /// Репозиторий последнего принятого идентификатора обновления.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку конфигурации, соединения или создания таблицы.
    pub async fn connect(url: &str, namespace: &str) -> Result<Self> {
        let pool = connect(url, namespace).await?;
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS nyagram_mariadb_bot_state (
                namespace VARBINARY(64) PRIMARY KEY,
                last_update_id BIGINT NOT NULL
             ) ENGINE=InnoDB",
        )
        .execute(&pool)
        .await
        .map_err(storage)?;
        Ok(Self {
            pool,
            namespace: namespace.to_owned(),
        })
    }
}

impl BotStateRepository for MariaDbBotStateRepository {
    fn load(&self) -> BoxFuture<Result<Option<i64>>> {
        let store = self.clone();
        Box::pin(async move {
            sqlx::query_scalar(
                "SELECT last_update_id FROM nyagram_mariadb_bot_state WHERE namespace = ?",
            )
            .bind(store.namespace.as_bytes())
            .fetch_optional(&store.pool)
            .await
            .map_err(storage)
        })
    }

    fn save(&self, id: i64) -> BoxFuture<Result<()>> {
        let store = self.clone();
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO nyagram_mariadb_bot_state (namespace, last_update_id) VALUES (?, ?)
                 ON DUPLICATE KEY UPDATE last_update_id = ?",
            )
            .bind(store.namespace.as_bytes())
            .bind(id)
            .bind(id)
            .execute(&store.pool)
            .await
            .map_err(storage)?;
            Ok(())
        })
    }
}
