use crate::api::*;
use serde::{de::DeserializeOwned, Serialize};
use std::{fmt, sync::Arc};

/// Клиент Telegram Bot API. Клоны используют общий пул HTTP-соединений.
///
/// # Доступность
///
/// Начиная с версии Nyagram 0.1.0.
#[derive(Clone)]
pub struct Bot(
    /// Конфигурация и HTTP-клиенты, общие для клонов клиента.
    Arc<Inner>,
);
/// Настройки клиента, общие для всех клонов.
struct Inner {
    /// Токен, добавляемый только к штатным URL Bot API.
    token: String,
    /// Базовый URL Telegram или локального сервера Bot API.
    base: String,
    /// Клиент HTTP, используемый при отсутствии пользовательского поставщика.
    http: reqwest::Client,
    /// Поставщик клиента для отдельного запроса и получатель ошибок транспорта.
    provider: Option<Arc<dyn crate::client::proxy::ClientProvider>>,
}
impl fmt::Debug for Bot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bot").finish_non_exhaustive()
    }
}
impl Bot {
    /// Создаёт клиент для публичного Bot API Telegram.
    ///
    /// # Параметры
    ///
    /// - `token` — токен бота от BotFather.
    ///
    /// # Возвращаемое значение
    ///
    /// Готовый клиент с общим пулом HTTP-соединений.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку конфигурации, если токен пуст или содержит недопустимые символы.
    pub fn new(token: impl Into<String>) -> Result<Self> {
        Self::with_base_url(token, "https://api.telegram.org")
    }
    /// Переопределить сервер для локального сервера Bot API или интеграционных тестов.
    ///
    /// # Параметры
    ///
    /// - `token` — токен бота Telegram.
    /// - `base` — базовый URL сервера Telegram Bot API.
    ///
    /// # Возвращаемое значение
    ///
    /// Клиент Telegram с указанными транспортными настройками.
    pub fn with_base_url(token: impl Into<String>, base: impl Into<String>) -> Result<Self> {
        crate::client::BotBuilder::new(token).base_url(base).build()
    }
    /// Настраивает транспортные настройки, такие как тайм-ауты и прокси.
    ///
    /// # Параметры
    ///
    /// - `token` — токен бота Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель клиента для указанного токена.
    pub fn builder(token: impl Into<String>) -> crate::client::BotBuilder {
        crate::client::BotBuilder::new(token)
    }
    /// Использует клиент HTTP с настройкой приложения и базовый URL Bot API.
    ///
    /// # Параметры
    ///
    /// - `token` — токен бота Telegram.
    /// - `base` — базовый URL сервера Telegram Bot API.
    /// - `http` — настроенный HTTP-клиент приложения.
    ///
    /// # Возвращаемое значение
    ///
    /// Клиент Telegram с указанными транспортными настройками.
    pub fn with_http_client(
        token: impl Into<String>,
        base: impl Into<String>,
        http: reqwest::Client,
    ) -> Result<Self> {
        let token = token.into();
        if token.is_empty()
            || !token
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '_' || c == '-')
        {
            return Err(Error::Configuration(
                "token is empty or contains invalid characters".into(),
            ));
        }
        let base = base.into();
        let url = reqwest::Url::parse(&base)
            .map_err(|_| Error::Configuration("invalid API base URL".into()))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Error::Configuration(
                "API base must be an HTTP(S) URL without credentials, query or fragment".into(),
            ));
        }
        Ok(Self(Arc::new(Inner {
            token,
            base: base.trim_end_matches('/').into(),
            http,
            provider: None,
        })))
    }
    /// Использует провайдера для выбора клиента HTTP для каждого исходящего запроса.
    ///
    /// # Параметры
    ///
    /// - `provider` — объект, выбирающий HTTP-клиент для запроса.
    ///
    /// # Возвращаемое значение
    ///
    /// Клиент Telegram, использующий указанный источник HTTP-клиентов.
    pub fn client_provider(self, provider: impl crate::client::proxy::ClientProvider) -> Self {
        Self(Arc::new(Inner {
            token: self.0.token.clone(),
            base: self.0.base.clone(),
            http: self.0.http.clone(),
            provider: Some(Arc::new(provider)),
        }))
    }
    /// Выбирает HTTP-клиент по настройкам прокси и адресу назначения.
    ///
    /// # Возвращаемое значение
    ///
    /// Выбранный HTTP-клиент вместе с меткой, используемой в диагностике.
    fn select_client(&self) -> crate::client::proxy::SelectedClient {
        self.0.provider.as_ref().map_or_else(
            || crate::client::proxy::SelectedClient::new("default", self.0.http.clone()),
            |provider| provider.select(&self.0.http),
        )
    }
    /// Отправляет HTTP-запрос и преобразует ошибку транспорта.
    ///
    /// # Параметры
    ///
    /// - `selected` — выбранный клиент и метка его маршрута.
    /// - `request` — подготовленный HTTP-запрос.
    ///
    /// # Возвращаемое значение
    ///
    /// HTTP-ответ Telegram для дальнейшего разбора.
    async fn send(
        &self,
        selected: &crate::client::proxy::SelectedClient,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        request
            .send()
            .await
            .map_err(|error| self.transport_error(selected, error))
    }
    /// Формирует ошибку транспорта с именем метода и очищенным сообщением.
    ///
    /// # Параметры
    ///
    /// - `selected` — выбранный клиент и метка его маршрута.
    /// - `error` — ошибка, которую обрабатывает или преобразует метод.
    ///
    /// # Возвращаемое значение
    ///
    /// Ошибка транспорта с очищенным сообщением и метаданными метода.
    pub(crate) fn transport_error(
        &self,
        selected: &crate::client::proxy::SelectedClient,
        error: reqwest::Error,
    ) -> Error {
        let error = Error::from(error);
        if let Some(provider) = &self.0.provider {
            provider.on_error(selected, &error);
        }
        error
    }
    /// Проверяет и отправляет типизированный запрос, затем декодирует ответ.
    ///
    /// Для отправки локального файла или байтов включите `multipart`.
    /// Идентификаторы файлов и ссылки передаются в JSON.
    ///
    /// # Параметры
    ///
    /// - `method` — запрос с заполненными обязательными полями.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `result` из ответа Telegram в типе `M::Response`.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку валидации, сети, Telegram или декодирования ответа.
    pub async fn execute<M: TelegramMethod>(&self, method: M) -> Result<M::Response> {
        method.validate()?;
        Self::validate_method(M::NAME)?;
        let files = method.attachments();
        if !files.is_empty() {
            #[cfg(feature = "multipart")]
            return self.multipart_request(M::NAME, &method, files).await;
            #[cfg(not(feature = "multipart"))]
            return Err(Error::Configuration(
                "enable the multipart feature to upload files".into(),
            ));
        }
        self.request(M::NAME, &method).await
    }
    /// Отправляет запрос и проверяет, что результат Telegram равен true.
    ///
    /// # Параметры
    ///
    /// - `method` — метод Bot API, имя которого указывается при ошибке.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` для ответа `true`. Ответ `false` считается ошибкой.
    #[cfg(feature = "full-api")]
    pub(crate) async fn execute_true<M: TelegramMethod<Response = bool>>(
        &self,
        method: M,
    ) -> Result<()> {
        crate::api::meta::expect_true(self.execute(method).await?, M::NAME)
    }
    /// Отправляет произвольное тело JSON в метод Bot API.
    ///
    /// Для проверки типизированных запросов и отправки вложений используйте [`Self::execute`].
    ///
    /// # Параметры
    ///
    /// - `method` — имя метода Bot API из ASCII-букв и цифр.
    /// - `body` — сериализуемое тело JSON запроса.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `result` из ответа Telegram, декодированное в тип `T`.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при неверном имени метода, сбое HTTP или несовместимом формате ответа.
    pub async fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        body: &impl Serialize,
    ) -> Result<T> {
        Self::validate_method(method)?;
        let selected = self.select_client();
        let request = selected
            .client
            .post(format!("{}/bot{}/{}", self.0.base, self.0.token, method))
            .json(body);
        let response = self.send(&selected, request).await?;
        self.decode(&selected, response).await
    }
    /// Проверяет запрос перед отправкой и указывает имя метода в ошибке.
    ///
    /// # Параметры
    ///
    /// - `method` — метод Bot API, имя которого указывается при ошибке.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если все проверяемые ограничения соблюдены. Нарушение ограничения
    /// возвращается как ошибка.
    fn validate_method(method: &str) -> Result<()> {
        if method.is_empty() || !method.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Error::Configuration("invalid method name".into()));
        }
        Ok(())
    }
    /// Декодирует ответ Telegram и обрабатывает ошибку API.
    ///
    /// # Параметры
    ///
    /// - `selected` — выбранный клиент и метка его маршрута.
    /// - `response` — полученный HTTP-ответ Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Десериализованный результат типа `T`.
    async fn decode<T: DeserializeOwned>(
        &self,
        selected: &crate::client::proxy::SelectedClient,
        response: reqwest::Response,
    ) -> Result<T> {
        #[derive(serde::Deserialize)]
        struct Envelope<'a> {
            ok: bool,
            #[serde(borrow, default, deserialize_with = "present_result")]
            result: Option<&'a serde_json::value::RawValue>,
            error_code: Option<i64>,
            description: Option<String>,
            parameters: Option<Parameters>,
        }
        fn present_result<'de, D: serde::Deserializer<'de>>(
            deserializer: D,
        ) -> std::result::Result<Option<&'de serde_json::value::RawValue>, D::Error> {
            serde::Deserialize::deserialize(deserializer).map(Some)
        }
        #[derive(serde::Deserialize)]
        struct Parameters {
            retry_after: Option<u64>,
            migrate_to_chat_id: Option<i64>,
        }
        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|error| self.transport_error(selected, error))?;
        let envelope: Envelope<'_> = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(_) if !status.is_success() => return Err(Error::Http(status.as_u16())),
            Err(error) => return Err(error.into()),
        };
        if !envelope.ok {
            return Err(Error::Telegram {
                code: envelope.error_code.unwrap_or(status.as_u16().into()),
                description: envelope
                    .description
                    .unwrap_or_else(|| "unknown error".into())
                    .replace(&self.0.token, "[REDACTED]"),
                retry_after: envelope.parameters.as_ref().and_then(|p| p.retry_after),
                migrate_to_chat_id: envelope.parameters.and_then(|p| p.migrate_to_chat_id),
            });
        }
        if !status.is_success() {
            return Err(Error::Http(status.as_u16()));
        }
        let result = envelope
            .result
            .ok_or_else(|| Error::Configuration("response lacks ok/result envelope".into()))?;
        Ok(serde_json::from_str(result.get())?)
    }
    /// Строит запрос multipart и добавляет локальные вложения.
    ///
    /// # Параметры
    ///
    /// - `method` — имя вызываемого метода Telegram.
    /// - `body` — сериализованные значения полей запроса.
    /// - `files` — буфер локальных вложений multipart-запроса.
    ///
    /// # Возвращаемое значение
    ///
    /// Ответ Telegram, декодированный в ожидаемый тип `T`.
    #[cfg(feature = "multipart")]
    async fn multipart_request<T: DeserializeOwned>(
        &self,
        method: &str,
        body: &impl Serialize,
        files: Vec<InputFile>,
    ) -> Result<T> {
        use crate::api::meta::input_file::{Source, UploadData};
        let value = serde_json::to_value(body)?;
        let fields = value
            .as_object()
            .ok_or_else(|| Error::Configuration("multipart request must be an object".into()))?;
        let mut form = reqwest::multipart::Form::new();
        for (name, value) in fields {
            if value.is_null() {
                continue;
            }
            let value = value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            form = form.text(name.clone(), value);
        }
        let mut seen = std::collections::HashSet::new();
        for file in files {
            let Source::Upload(upload) = file.source else {
                continue;
            };
            if !seen.insert(upload.id) {
                continue;
            }
            let part = match &upload.data {
                UploadData::Bytes(bytes) => reqwest::multipart::Part::stream_with_length(
                    reqwest::Body::from(bytes.clone()),
                    bytes.len() as u64,
                ),
                UploadData::Path(path) => {
                    let file = tokio::fs::File::open(path)
                        .await
                        .map_err(|_| Error::Configuration("cannot open upload file".into()))?;
                    let size = file
                        .metadata()
                        .await
                        .map_err(|_| Error::Configuration("cannot stat upload file".into()))?
                        .len();
                    reqwest::multipart::Part::stream_with_length(
                        reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(file)),
                        size,
                    )
                }
            }
            .file_name(upload.name.clone());
            form = form.part(format!("nyagram_{}", upload.id), part);
        }
        let selected = self.select_client();
        let request = selected
            .client
            .post(format!("{}/bot{}/{}", self.0.base, self.0.token, method))
            .multipart(form);
        let response = self.send(&selected, request).await?;
        self.decode(&selected, response).await
    }
    /// Открывает HTTP-ответ для скачивания файла по пути Telegram.
    ///
    /// # Параметры
    ///
    /// - `path` — путь к файлу, полученный из ответа Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Выбранный HTTP-клиент и ответ, из которого можно прочитать файл.
    #[cfg(feature = "files")]
    pub(crate) async fn file_response(
        &self,
        path: &str,
    ) -> Result<(crate::client::proxy::SelectedClient, reqwest::Response)> {
        if path.starts_with('/')
            || path
                .split('/')
                .any(|segment| segment == ".." || segment == ".")
        {
            return Err(Error::Configuration("invalid Telegram file path".into()));
        }
        let mut url = reqwest::Url::parse(&self.0.base)
            .map_err(|_| Error::Configuration("invalid API URL".into()))?;
        {
            let mut segments = url
                .path_segments_mut()
                .map_err(|_| Error::Configuration("invalid API URL".into()))?;
            segments
                .pop_if_empty()
                .push("file")
                .push(&format!("bot{}", self.0.token));
            for part in path.split('/') {
                segments.push(part);
            }
        }
        let selected = self.select_client();
        let response = self
            .send(&selected, selected.client.get(url))
            .await?
            .error_for_status()?;
        Ok((selected, response))
    }
    /// Отправляет простой текст на цифровой идентификатор чата или имя пользователя.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `text` — обычный текст нового сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение, которое Telegram создал в целевом чате.
    pub async fn send_message(
        &self,
        chat_id: impl Into<ChatId>,
        text: impl Into<String>,
    ) -> Result<Message> {
        self.execute(methods::SendMessage::new(text.into()).chat_id(chat_id))
            .await
    }
    /// Регистрирует общедоступный веб-хук HTTPS для сообщений и запросов обратного вызова. Telegram
    /// отправляет предоставленный токен в своем секретном заголовке.
    ///
    /// # Параметры
    ///
    /// - `url` — публичный HTTPS-адрес webhook.
    /// - `secret` — необязательный секрет для проверки входящих запросов.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn set_webhook(
        &self,
        url: impl Into<String>,
        secret: impl Into<String>,
    ) -> Result<bool> {
        let (url, secret) = (url.into(), secret.into());
        validation::webhook_registration(&url, Some(&secret), None, false)?;
        self.execute(
            methods::SetWebhook::new(url)
                .secret_token(secret)
                .allowed_updates(vec!["message".into(), "callback_query".into()]),
        )
        .await
    }
    /// Удалите веб-хук, необязательно отбрасывая ожидающие обновления.
    ///
    /// # Параметры
    ///
    /// - `drop_pending_updates` — удалить накопленные обновления вместе с webhook.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn delete_webhook(&self, drop_pending_updates: bool) -> Result<bool> {
        self.execute(methods::DeleteWebhook::new().drop_pending_updates(drop_pending_updates))
            .await
    }
    /// Получает текущий URL-адрес веб-хука и информацию о доставке.
    ///
    /// # Возвращаемое значение
    ///
    /// Настройки зарегистрированного webhook и сведения Telegram о доставке.
    pub async fn get_webhook_info(&self) -> Result<WebhookInfo> {
        self.execute(methods::GetWebhookInfo::new()).await
    }
    /// Запрашивает сведения о текущем боте.
    ///
    /// # Возвращаемое значение
    ///
    /// Пользователь Telegram, представляющий бота.
    pub async fn get_me(&self) -> Result<User> {
        self.request("getMe", &serde_json::json!({})).await
    }
    /// Признает запрос обратного вызова и необязательно показывает короткое уведомление.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор callback-запроса кнопки.
    /// - `text` — необязательный текст уведомления для пользователя.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn answer_callback_query(&self, id: &str, text: Option<&str>) -> Result<bool> {
        let mut method = methods::AnswerCallbackQuery::new(id.to_owned());
        method.text = text.map(str::to_owned);
        self.execute(method).await
    }

    /// Заменяет текст сообщения, идентифицированного идентификатором чата и идентификатором сообщения.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата с сообщением.
    /// - `message_id` — идентификатор сообщения в указанном чате.
    /// - `text` — новый текст сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Отредактированное сообщение.
    pub async fn edit_message_text(
        &self,
        chat_id: i64,
        message_id: i64,
        text: impl Into<String>,
    ) -> Result<Message> {
        let method = methods::EditMessageText::new()
            .chat_id(chat_id)
            .message_id(message_id)
            .text(text);
        method.validate()?;
        self.request(methods::EditMessageText::NAME, &method).await
    }
    /// Заменяет текст сообщения, идентифицированного идентификатором встроенного сообщения.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор сообщения, отправленного через inline-режим.
    /// - `text` — новый текст сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn edit_inline_message_text(
        &self,
        id: &str,
        text: impl Into<String>,
    ) -> Result<bool> {
        let method = methods::EditMessageText::new()
            .inline_message_id(id)
            .text(text);
        method.validate()?;
        self.request(methods::EditMessageText::NAME, &method).await
    }
}
