//! Хранилище контрольно-пропускных пунктов для возобновления длительного опроса.

#[cfg(feature = "mariadb")]
pub use crate::mariadb::MariaDbBotStateRepository;
use crate::*;
use std::sync::{Arc, Mutex};
/// Сохраняет недавно принятый идентификатор обновления для одного бота.
///
/// Опросы возобновляются на хранимом ID плюс один. Сохраненный ID отмечает прием к отправке. Завершение
/// работы Handler отслеживается отдельно.
pub trait BotStateRepository: Send + Sync + 'static {
    /// Загружает контрольно-пропускной пункт. Возвращает `None` для свежего хранилища.
    ///
    /// # Возвращаемое значение
    ///
    /// Асинхронный результат чтения последнего идентификатора обновления или `None`, если позиции
    /// ещё нет.
    fn load(&self) -> BoxFuture<Result<Option<i64>>>;
    /// Сохраняет идентификатор обновления в качестве текущего контрольного пункта.
    ///
    /// # Параметры
    ///
    /// - `last_update_id` — идентификатор последнего принятого обновления.
    ///
    /// # Возвращаемое значение
    ///
    /// Задача сохранения контрольной позиции. При успешной записи возвращает `Ok(())`.
    fn save(&self, last_update_id: i64) -> BoxFuture<Result<()>>;
}
/// Контрольно-пропускной пункт, совместно используемый клонами.
#[derive(Clone, Default)]
pub struct InMemoryBotStateRepository(
    /// Общая позиция обновлений, хранимая в памяти.
    Arc<Mutex<Option<i64>>>,
);
impl BotStateRepository for InMemoryBotStateRepository {
    fn load(&self) -> BoxFuture<Result<Option<i64>>> {
        let result = *self.0.lock().unwrap_or_else(|e| e.into_inner());
        Box::pin(async move { Ok(result) })
    }
    fn save(&self, id: i64) -> BoxFuture<Result<()>> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
        Box::pin(async { Ok(()) })
    }
}
#[cfg(feature = "sqlite")]
mod database {
    use super::*;
    use rusqlite::OptionalExtension;
    /// Контрольно-пропускной пункт SQLite для названного бота. Требуется функция `sqlite`.
    #[derive(Clone)]
    pub struct DatabaseBotStateRepository {
        /// Хранилище базы данных для чтения и записи позиции обновлений.
        database: SqliteSessionStore,
        /// Ключ позиции обновлений в базе данных.
        key: String,
    }
    impl DatabaseBotStateRepository {
        /// Открывает базу данных и при необходимости создает таблицу контрольно-пропускных пунктов.
        ///
        /// # Параметры
        ///
        /// - `path` — путь к файлу базы SQLite.
        /// - `bot_key` — ключ сохранённой позиции конкретного бота.
        ///
        /// # Возвращаемое значение
        ///
        /// Хранилище позиции бота в SQLite с подготовленной таблицей.
        pub async fn open(
            path: impl AsRef<std::path::Path>,
            bot_key: impl Into<String>,
        ) -> Result<Self> {
            let database = SqliteSessionStore::open(path).await?;
            database.run(|connection|connection.execute_batch("CREATE TABLE IF NOT EXISTS nyagram_bot_state (bot_key TEXT PRIMARY KEY,last_update_id INTEGER NOT NULL)").map_err(|e|Error::Session(e.to_string()))).await?;
            Ok(Self {
                database,
                key: bot_key.into(),
            })
        }
    }
    impl BotStateRepository for DatabaseBotStateRepository {
        fn load(&self) -> BoxFuture<Result<Option<i64>>> {
            let store = self.clone();
            Box::pin(async move {
                store
                    .database
                    .run(move |connection| {
                        connection
                            .query_row(
                                "SELECT last_update_id FROM nyagram_bot_state WHERE bot_key=?1",
                                [store.key],
                                |row| row.get(0),
                            )
                            .optional()
                            .map_err(|e| Error::Session(e.to_string()))
                    })
                    .await
            })
        }
        fn save(&self, id: i64) -> BoxFuture<Result<()>> {
            let store = self.clone();
            Box::pin(async move {
                store.database.run(move|connection|{connection.execute("INSERT INTO nyagram_bot_state VALUES (?1,?2) ON CONFLICT(bot_key) DO UPDATE SET last_update_id=excluded.last_update_id",rusqlite::params![store.key,id]).map_err(|e|Error::Session(e.to_string()))?;Ok(())}).await
            })
        }
    }
}
#[cfg(feature = "sqlite")]
pub use database::DatabaseBotStateRepository;
#[cfg(feature = "redis")]
mod redis_repository {
    use super::*;
    /// Контрольно-пропускной пункт Redis, хранящийся под пространством имен. Требуется функция
    /// `redis`.
    #[derive(Clone)]
    pub struct RedisBotStateRepository {
        /// Подключение для чтения и записи позиции обновлений в Redis.
        connection: redis::aio::ConnectionManager,
        /// Ключ Redis для позиции обновлений.
        key: String,
    }
    impl RedisBotStateRepository {
        /// Открывает соединение с использованием пространства имен от 1 до 64 букв ASCII, цифр,
        /// подчеркиваний или дефисов.
        ///
        /// # Параметры
        ///
        /// - `url` — строка подключения к Redis.
        /// - `namespace` — пространство имён для разделения записей разных ботов.
        ///
        /// # Возвращаемое значение
        ///
        /// Хранилище позиции бота с подключением к Redis.
        pub async fn connect(url: &str, namespace: &str) -> Result<Self> {
            if namespace.is_empty()
                || namespace.len() > 64
                || !namespace
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
            {
                return Err(Error::Configuration(
                    "invalid Redis repository namespace".into(),
                ));
            }
            let client = redis::Client::open(url)
                .map_err(|_| Error::Configuration("invalid Redis URL".into()))?;
            let connection = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                client.get_connection_manager(),
            )
            .await
            .map_err(|_| Error::Session("Redis connection timed out".into()))?
            .map_err(|e| Error::Session(format!("Redis connection failed: {:?}", e.kind())))?;
            Ok(Self {
                connection,
                key: format!("{{nyagram:{namespace}}}:last-update"),
            })
        }
    }
    impl BotStateRepository for RedisBotStateRepository {
        fn load(&self) -> BoxFuture<Result<Option<i64>>> {
            let mut store = self.clone();
            Box::pin(async move {
                redis::cmd("GET")
                    .arg(store.key)
                    .query_async(&mut store.connection)
                    .await
                    .map_err(|e| Error::Session(e.to_string()))
            })
        }
        fn save(&self, id: i64) -> BoxFuture<Result<()>> {
            let mut store = self.clone();
            Box::pin(async move {
                redis::cmd("SET")
                    .arg(store.key)
                    .arg(id)
                    .query_async(&mut store.connection)
                    .await
                    .map_err(|e| Error::Session(e.to_string()))
            })
        }
    }
}
#[cfg(feature = "redis")]
pub use redis_repository::RedisBotStateRepository;
