use crate::api::*;
use std::{fmt, time::Duration};
/// Конфигурирует общий клиент HTTP для запросов Telegram Bot API.
pub struct BotBuilder {
    /// Токен Telegram-бота для обращения к Bot API.
    token: String,
    /// Базовый адрес Telegram Bot API.
    base: String,
    /// Общий предел времени HTTP-запроса.
    timeout: Duration,
    /// Предельное время установки HTTP-соединения.
    connect_timeout: Duration,
    /// Адрес HTTP-прокси, если он настроен.
    proxy: Option<String>,
    /// Правила маршрутизации запросов в обход прокси.
    direct: bool,
}
impl fmt::Debug for BotBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BotBuilder")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}
impl BotBuilder {
    /// Создаёт построитель со стандартным адресом Telegram Bot API и тайм-аутами.
    ///
    /// # Параметры
    ///
    /// - `token` — токен Telegram-бота.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель HTTP-клиента.
    pub fn new(token: impl Into<String>) -> Self {
        Self {
            token: token.into(),
            base: "https://api.telegram.org".into(),
            timeout: Duration::from_secs(45),
            connect_timeout: Duration::from_secs(10),
            proxy: None,
            direct: false,
        }
    }
    /// Устанавливает базовый адрес сервера Bot API.
    ///
    /// # Параметры
    ///
    /// - `url` — базовый адрес HTTP или HTTPS.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель HTTP-клиента с применённой настройкой.
    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base = url.into();
        self
    }
    /// Задаёт общий тайм-аут HTTP-запроса. Для long polling он должен позволять дождаться ответа.
    ///
    /// # Параметры
    ///
    /// - `value` — максимальная длительность HTTP-запроса.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель HTTP-клиента с применённой настройкой.
    pub fn timeout(mut self, value: Duration) -> Self {
        self.timeout = value;
        self
    }
    /// Задаёт тайм-аут установки HTTP-соединения.
    ///
    /// # Параметры
    ///
    /// - `value` — максимальное время установки соединения.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель HTTP-клиента с применённой настройкой.
    pub fn connect_timeout(mut self, value: Duration) -> Self {
        self.connect_timeout = value;
        self
    }
    /// Отключает явно настроенный прокси и прокси из переменных окружения.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель HTTP-клиента с применённой настройкой.
    pub fn direct(mut self) -> Self {
        self.direct = true;
        self.proxy = None;
        self
    }
    /// Направляет запросы через прокси. Для SOCKS нужна возможность `socks`.
    ///
    /// # Параметры
    ///
    /// - `url` — адрес прокси с указанием схемы.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель HTTP-клиента с применённой настройкой.
    pub fn proxy(mut self, url: impl Into<String>) -> Self {
        self.direct = false;
        self.proxy = Some(url.into());
        self
    }
    /// Проверяет настройки транспорта и создаёт клиент Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый HTTP-клиент Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при некорректных настройках или сбое создания HTTP-клиента.
    pub fn build(self) -> Result<Bot> {
        if self.timeout.is_zero() || self.connect_timeout.is_zero() {
            return Err(Error::Configuration(
                "HTTP timeouts must be positive".into(),
            ));
        }
        let mut client = reqwest::Client::builder()
            .timeout(self.timeout)
            .connect_timeout(self.connect_timeout)
            .redirect(reqwest::redirect::Policy::none());
        if self.direct {
            client = client.no_proxy();
        }
        if let Some(proxy) = self.proxy {
            client = client.proxy(
                reqwest::Proxy::all(proxy)
                    .map_err(|_| Error::Configuration("invalid proxy URL".into()))?,
            );
        }
        Bot::with_http_client(self.token, self.base, client.build()?)
    }
}
