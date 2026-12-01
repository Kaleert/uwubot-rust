//! Настройки TOML для клиентского и бот-приложения HTTP.

use crate::*;
use serde::Deserialize;
use std::{fmt, time::Duration};
/// Конфигурация считывалась с TOML по умолчанию для опущенных полей.
///
/// Например, настройте источник токенов и параллелизм, сохраняя при этом сервер Bot API по умолчанию и
/// тайм-ауты.
///
/// ```
/// use nyagram::config::NyagramConfig;
///
/// let settings = NyagramConfig::from_toml(
///     "token_env = 'MY_BOT_TOKEN'\nconcurrency = 8",
/// )?;
/// assert_eq!(settings.concurrency, 8);
/// # Ok::<(), nyagram::Error>(())
/// ```
#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NyagramConfig {
    /// Явный токен бота имеет приоритет над переменной окружающей среды.
    pub token: Option<String>,
    /// Переменная среды для чтения при опущении `token`.
    pub token_env: String,
    /// HTTP(S) базовый URL сервера Bot API.
    pub api_base_url: String,
    /// Необязательное имя пользователя бота для сопоставления команд, адресованных этому боту.
    pub bot_username: Option<String>,
    /// Максимальное количество обновлений, обрабатываемых одновременно транспортом.
    pub concurrency: usize,
    /// Общий HTTP запрос тайм-аута. Для длительного опроса дайте время для ожидания сервера и
    /// накладных расходов сети.
    pub request_timeout_seconds: u64,
    /// Тайм-аут для установления соединения HTTP.
    pub connect_timeout_seconds: u64,
    /// Дополнительный явный прокси-адрес HTTP. URL-адреса SOCKS требуют функции `socks`.
    pub proxy: Option<String>,
    /// Стоит ли проверять наличие Nyagram при запуске встроенного транспорта.
    #[cfg(any(feature = "polling", feature = "webhook"))]
    pub check_updates: bool,
    /// Длинные варианты опроса из таблицы TOML `[polling]`.
    #[cfg(feature = "polling")]
    pub polling: crate::core::polling::PollingConfig,
}
impl Default for NyagramConfig {
    fn default() -> Self {
        Self {
            token: None,
            token_env: "TELEGRAM_BOT_TOKEN".into(),
            api_base_url: "https://api.telegram.org".into(),
            bot_username: None,
            concurrency: 32,
            request_timeout_seconds: 45,
            connect_timeout_seconds: 10,
            proxy: None,
            #[cfg(any(feature = "polling", feature = "webhook"))]
            check_updates: true,
            #[cfg(feature = "polling")]
            polling: Default::default(),
        }
    }
}
impl fmt::Debug for NyagramConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NyagramConfig")
            .field("concurrency", &self.concurrency)
            .finish_non_exhaustive()
    }
}
impl NyagramConfig {
    /// Парсирует TOML и отклоняет неизвестные ключи. При создании приложения запускаются
    /// семантические проверки.
    ///
    /// # Параметры
    ///
    /// - `input` — содержимое конфигурации TOML.
    ///
    /// # Возвращаемое значение
    ///
    /// Структура настроек приложения, разобранная из TOML.
    pub fn from_toml(input: &str) -> Result<Self> {
        toml::from_str(input).map_err(|_| Error::Configuration("invalid TOML configuration".into()))
    }
    /// Прочитывает файл UTF-8 TOML и анализирует его настройки.
    ///
    /// # Параметры
    ///
    /// - `path` — путь к файлу конфигурации TOML.
    ///
    /// # Возвращаемое значение
    ///
    /// Структура настроек приложения, разобранная из TOML.
    pub async fn load(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::from_toml(&tokio::fs::read_to_string(path).await?)
    }
    /// Решает токен и готовит конструктор приложений, не связываясь с Telegram.
    ///
    /// Возвращает недействительные варианты опроса перед созданием клиента HTTP.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель Nyagram с клиентом и настройками из конфигурации.
    pub fn application(&self) -> Result<Nyagram> {
        #[cfg(feature = "polling")]
        self.polling.validate()?;

        let token = self
            .token
            .clone()
            .or_else(|| std::env::var(&self.token_env).ok())
            .ok_or_else(|| Error::Configuration("bot token is not configured".into()))?;
        let mut builder = crate::client::BotBuilder::new(token)
            .base_url(&self.api_base_url)
            .timeout(Duration::from_secs(self.request_timeout_seconds))
            .connect_timeout(Duration::from_secs(self.connect_timeout_seconds));
        if let Some(proxy) = &self.proxy {
            builder = builder.proxy(proxy);
        }
        let mut app = Nyagram::new(builder.build()?).concurrency(self.concurrency);
        #[cfg(any(feature = "polling", feature = "webhook"))]
        {
            app = app.check_updates(self.check_updates);
        }
        #[cfg(feature = "polling")]
        {
            app = app.polling_options(self.polling.clone());
        }
        if let Some(username) = &self.bot_username {
            app = app.bot_username(username);
        }
        Ok(app)
    }
}
