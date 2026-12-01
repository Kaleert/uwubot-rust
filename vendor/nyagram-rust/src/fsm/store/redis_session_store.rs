use crate::*;
use std::{sync::OnceLock, time::Duration};
/// Lua-скрипт атомарной записи с проверкой ревизии сессии.
const CAS: &str = r#"
local current=redis.call('HGET',KEYS[1],'version') or ''
if current ~= ARGV[1] then return 0 end
if ARGV[2] == 'delete' then redis.call('DEL',KEYS[1]);return 1 end
local ttl = ARGV[4]
-- PEXPIRE adds the server clock to the relative TTL. Check large values before
-- writing because Redis does not roll back commands on a Lua error.
if #ttl == 19 then
    local time = redis.call('TIME')
    local now = tonumber(time[1]) * 1000 + math.floor(tonumber(time[2]) / 1000)
    -- Split the sum into six-digit chunks to keep it exact in Lua numbers.
    local tail = tonumber(string.sub(ttl, -6)) + now % 1000000
    local head = tonumber(string.sub(ttl, 1, -7)) + math.floor(now / 1000000)
        + math.floor(tail / 1000000)
    if head > 9223372036854 or (head == 9223372036854 and tail % 1000000 > 775807) then
        return redis.error_reply('session TTL overflow')
    end
end
redis.call('INCR',KEYS[2])
local version=redis.call('GET',KEYS[2])
redis.call('HSET',KEYS[1],'version',version,'payload',ARGV[3])
redis.call('PEXPIRE',KEYS[1],ttl)
return 1
"#;
/// Подготовленный Lua-скрипт, который повторно используется при записи сессий.
static SCRIPT: OnceLock<redis::Script> = OnceLock::new();
/// Redis-поддерживаемое сессионное хранилище с пробелами имен и проверками атомной ревизии.
#[derive(Clone)]
pub struct RedisSessionStore {
    /// Клонируемое подключение к Redis.
    connection: redis::aio::ConnectionManager,
    /// Префикс пространства имён ключей хранилища.
    prefix: String,
}
impl RedisSessionStore {
    /// Соединяется с использованием пространства имен ASCII из 1-64 букв, цифр, подчеркиваний или дефисов.
    ///
    /// # Параметры
    ///
    /// - `url` — строка подключения к Redis.
    /// - `namespace` — пространство имён для разделения записей разных ботов.
    ///
    /// # Возвращаемое значение
    ///
    /// Хранилище сессий с установленным подключением к Redis.
    pub async fn connect(url: &str, namespace: &str) -> Result<Self> {
        if namespace.is_empty()
            || namespace.len() > 64
            || !namespace
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c))
        {
            return Err(Error::Configuration(
                "invalid Redis session namespace".into(),
            ));
        }
        let client = redis::Client::open(url)
            .map_err(|_| Error::Configuration("invalid Redis URL".into()))?;
        let connection =
            tokio::time::timeout(Duration::from_secs(10), client.get_connection_manager())
                .await
                .map_err(|_| Error::Session("Redis connection timed out".into()))?
                .map_err(|e| Error::Session(format!("Redis connection failed: {:?}", e.kind())))?;
        Ok(Self {
            connection,
            prefix: format!("{{nyagram:{namespace}}}"),
        })
    }
    /// Строит ключ Redis для указанной сессии.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ сессии Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Ключ Redis с префиксом пространства имён и идентификаторами сессии.
    fn key(&self, key: SessionKey) -> String {
        format!("{}:session:{}:{}", self.prefix, key.chat_id, key.user_id)
    }
}
impl SessionStore for RedisSessionStore {
    fn load(&self, key: SessionKey) -> BoxFuture<Result<Option<SessionSnapshot>>> {
        let store = self.clone();
        Box::pin(async move {
            let key = store.key(key);
            let mut connection = store.connection;
            let (version, payload): (Option<String>, Option<String>) = redis::cmd("HMGET")
                .arg(key)
                .arg("version")
                .arg("payload")
                .query_async(&mut connection)
                .await
                .map_err(|e| Error::Session(e.to_string()))?;
            match (version, payload) {
                (None, None) => Ok(None),
                (Some(version), Some(payload)) => Ok(Some(SessionSnapshot {
                    version: version
                        .parse()
                        .map_err(|_| Error::Session("invalid Redis session version".into()))?,
                    session: serde_json::from_str(&payload)
                        .map_err(|e| Error::Session(e.to_string()))?,
                })),
                _ => Err(Error::Session("incomplete Redis session".into())),
            }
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
            let key = store.key(key);
            let revision = format!("{}:revision", store.prefix);
            let mut connection = store.connection;
            let (mode, payload, millis) = match replacement {
                Some(value) => (
                    "set",
                    serde_json::to_string(&value).map_err(|e| Error::Session(e.to_string()))?,
                    i64::try_from(ttl.as_nanos().div_ceil(1_000_000))
                        .map_err(|_| Error::Session("Redis TTL overflow".into()))?,
                ),
                None => ("delete", String::new(), 0),
            };
            let changed: i64 = SCRIPT
                .get_or_init(|| redis::Script::new(CAS))
                .key(key)
                .key(revision)
                .arg(expected.map(|v| v.to_string()).unwrap_or_default())
                .arg(mode)
                .arg(payload)
                .arg(millis)
                .invoke_async(&mut connection)
                .await
                .map_err(|e| Error::Session(e.to_string()))?;
            Ok(changed == 1)
        })
    }
}
