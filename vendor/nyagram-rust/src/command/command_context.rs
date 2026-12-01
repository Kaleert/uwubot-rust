use crate::api::{methods::SendMessage, Bot, Message, Update};
use crate::*;
use std::{
    any::{Any, TypeId},
    collections::HashMap,
    ops::Deref,
    sync::Arc,
};

#[derive(Clone, Default)]
/// Общие зависимости приложений, индексируемые их типами Rust.
pub struct AppState(
    /// Зарегистрированные данные приложения, разделяемые между обработчиками.
    Arc<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
);
impl AppState {
    /// Хранит значение для своего типа, заменяя любое предыдущее значение этого типа.
    ///
    /// # Параметры
    ///
    /// - `value` — зависимость, регистрируемая по её типу Rust.
    pub fn insert<T: Send + Sync + 'static>(&mut self, value: T) {
        Arc::make_mut(&mut self.0).insert(TypeId::of::<T>(), Arc::new(value));
    }
    /// Клонирует ссылку на зависимость или возвращает ошибку, если зависимость не зарегистрирована.
    ///
    /// # Возвращаемое значение
    ///
    /// Ссылка на зарегистрированную зависимость указанного типа.
    pub fn get<T: Send + Sync + 'static>(&self) -> Result<State<T>> {
        self.0
            .get(&TypeId::of::<T>())
            .cloned()
            .and_then(|v| v.downcast::<T>().ok())
            .map(State)
            .ok_or(Error::MissingState(std::any::type_name::<T>()))
    }
}
/// Общая зависимость приложения, полученная из контекста обработчика.
pub struct State<T>(
    /// Общая государственная ценность приложения.
    pub Arc<T>,
);
impl<T> Clone for State<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T> Deref for State<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

#[derive(Clone)]
/// Текущее обновление Telegram, выбранный бот и зависимости обработчика.
///
/// Состав контекста зависит от вида обновления. Методы доступа к чату,
/// сообщению и пользователю обрабатывают отсутствие соответствующих данных.
pub struct Context {
    /// Бот выбран для ответа на это обновление.
    pub bot: Bot,
    /// Доступные обработчику меню.
    pub(crate) ui: Arc<crate::ui::UIRegistry>,
    /// Исходное обновление, общее для всех обработчиков события.
    pub update: Arc<Update>,
    /// Зарегистрированные зависимости приложения.
    pub(crate) state: AppState,
    #[cfg(feature = "i18n")]
    /// Каталоги переводов и правило выбора языка.
    pub(crate) locale_service: Arc<crate::i18n::LocaleService>,
    /// Позиционные аргументы команды после разбора.
    pub(crate) arguments: Arc<[String]>,
    /// Именованные значения, извлечённые из шаблона callback.
    pub(crate) variables: Arc<HashMap<String, String>>,
    /// Метаданные команд, используемые для справки и проверки маршрута.
    pub(crate) registry: Arc<crate::core::registry::CommandRegistry>,
    /// Проверки прав и уровня доступа.
    pub(crate) access: crate::security::AccessPolicy,
    /// Ожидаемое время до следующего вызова при превышении лимита.
    pub(crate) retry_after: Option<std::time::Duration>,
    /// Формат команды для ответа при ошибке аргументов.
    pub(crate) command_usage: Option<String>,
    /// Индекс активного обработчика в диспетчере.
    pub(crate) handler_index: Option<usize>,
    /// Действие при отказе в доступе.
    pub(crate) denied_action: crate::security::AccessDeniedAction,
    #[cfg(feature = "fsm")]
    /// Общий менеджер FSM-сессий.
    pub(crate) sessions: SessionManager,
}
impl Context {
    /// Возвращает метаданные для активной команды, когда она доступна.
    ///
    /// # Возвращаемое значение
    ///
    /// Метаданные текущей команды или `None`, если обновление обрабатывает другой маршрут.
    pub fn command_meta(&self) -> Option<&CommandMeta> {
        self.registry.for_handler(self.handler_index?)
    }
    /// Выберите меню по его зарегистрированному идентификатору.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор зарегистрированного или создаваемого меню.
    ///
    /// # Возвращаемое значение
    ///
    /// Общая ссылка на зарегистрированное меню.
    pub fn menu(&self, id: &str) -> Result<Arc<crate::ui::Menu>> {
        self.ui.menu(id)
    }
    /// Отправляет зарегистрированное меню в текущий чат.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор зарегистрированного или создаваемого меню.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после отправки меню в текущий чат.
    pub async fn reply_menu(&self, id: &str) -> Result<()> {
        self.menu(id)?.reply(self).await
    }
    /// Командные списки видны текущему пользователю и чату.
    ///
    /// # Возвращаемое значение
    ///
    /// Команды, доступные в текущем чате текущему пользователю.
    pub async fn available_commands(&self) -> Result<Vec<CommandMeta>> {
        HelpGenerator::commands(self).await
    }
    /// Форматирует видимые команды в виде простого текста.
    ///
    /// # Возвращаемое значение
    ///
    /// Текст справки для команд, доступных в текущем контексте.
    pub async fn help_text(&self) -> Result<String> {
        HelpGenerator::generate(self).await
    }
    /// HTML-форматированная, фильтрованная с разрешениями помощь, эквивалентная Java
    /// HelpGenerator.
    ///
    /// # Возвращаемое значение
    ///
    /// HTML-справка для команд, доступных в текущем контексте.
    pub async fn help_html(&self) -> Result<String> {
        HelpGenerator::generate_html(self).await
    }
    /// Отправляет отфильтрованную с разрешения помощь, разделенную на сообщения по мере необходимости.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после отправки всех частей справки.
    pub async fn reply_help(&self) -> Result<()> {
        for page in HelpGenerator::pages(&self.help_text().await?) {
            self.reply(page).await?;
        }
        Ok(())
    }
    /// Возвращает признанный вид событий Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Распознанный тип события или `None`, если подходящий тип не найден.
    pub fn event_type(&self) -> Option<crate::event::EventType> {
        self.update.event_type()
    }
    /// Декодирует данные текущего события в запрошенный тип.
    ///
    /// # Возвращаемое значение
    ///
    /// Данные текущего события в типе `T`.
    pub fn event_data<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        self.update.event_data()
    }
    /// Декодирует текущее сообщение как тип, определяемый приложением.
    ///
    /// # Возвращаемое значение
    ///
    /// Текущее сообщение, десериализованное в тип `T`.
    pub fn decode_message<T: serde::de::DeserializeOwned>(&self) -> Result<T> {
        transcode(self.message().ok_or(Error::MissingContext("message"))?)
    }
    /// возвращает ссылку на доступное сообщение, связанное с обновлением.
    ///
    /// # Возвращаемое значение
    ///
    /// Доступное сообщение из обновления или `None`, если такого сообщения нет.
    pub fn message(&self) -> Option<&Message> {
        self.update
            .message
            .as_deref()
            .or(self.update.edited_message.as_deref())
            .or(self.update.channel_post.as_deref())
            .or(self.update.edited_channel_post.as_deref())
            .or(self.update.business_message.as_deref())
            .or(self.update.edited_business_message.as_deref())
            .or(self.update.guest_message.as_deref())
            .or_else(|| {
                self.update
                    .callback_query
                    .as_ref()?
                    .message
                    .as_deref()?
                    .as_message()
            })
    }
    /// Возвращает ссылку на текущий текст сообщения, когда он присутствует.
    ///
    /// # Возвращаемое значение
    ///
    /// Текст сообщения или `None`, если поле отсутствует.
    pub fn text(&self) -> Option<&str> {
        self.message()?.text.as_deref()
    }
    /// Текст или подпись текущего сообщения, отражающая getTextOrCaption Java.
    ///
    /// # Возвращаемое значение
    ///
    /// Непустой текст или непустая подпись сообщения. При отсутствии обоих возвращает `None`.
    pub fn text_or_caption(&self) -> Option<&str> {
        self.message()?.text_or_caption()
    }
    /// Возвращает ссылку на пользователя, связанную с событием, когда присутствует.
    ///
    /// # Возвращаемое значение
    ///
    /// Ссылка на пользователя события или `None`, если пользователя определить нельзя.
    pub fn user(&self) -> Option<&crate::api::User> {
        self.update.event_user()
    }
    /// Клонирует пользователя Telegram или возвращает ошибку с отсутствующим контекстом.
    ///
    /// # Возвращаемое значение
    ///
    /// Копия пользователя Telegram из текущего события.
    pub fn telegram_user(&self) -> Result<crate::api::User> {
        self.user().cloned().ok_or(Error::MissingContext("user"))
    }
    /// Возвращает языковой код, предоставленный Telegram для текущего пользователя.
    ///
    /// # Возвращаемое значение
    ///
    /// Код языка Telegram или `None`, если Telegram его не передал.
    pub fn language_code(&self) -> Option<&str> {
        self.user()?.language_code.as_deref()
    }
    /// Решает локализацию для этого обновления с помощью настроенного локального сервиса.
    ///
    /// # Возвращаемое значение
    ///
    /// Код локали, выбранной для текущего обновления.
    #[cfg(feature = "i18n")]
    pub fn locale(&self) -> String {
        self.locale_service.resolve(self)
    }
    /// Получает разрешение перевода для ключа локализации и каталога.
    ///
    /// # Параметры
    ///
    /// - `key` — ключ фразы в каталоге переводов.
    ///
    /// # Возвращаемое значение
    ///
    /// Объект перевода, в который можно подставить параметры фразы.
    #[cfg(feature = "i18n")]
    pub fn translate(&self, key: &str) -> Result<crate::i18n::TranslationResolver> {
        self.locale_service.translate(&self.locale(), key)
    }
    /// Возвращает текущий идентификатор пользователя или ошибку с отсутствующим контекстом.
    ///
    /// # Возвращаемое значение
    ///
    /// Идентификатор пользователя текущего события.
    pub fn user_id(&self) -> Result<i64> {
        self.user()
            .map(|user| user.id)
            .ok_or(Error::MissingContext("user"))
    }
    /// Возвращает идентификатор чата, связанный с событием, когда он доступен.
    ///
    /// # Возвращаемое значение
    ///
    /// Идентификатор чата текущего события.
    pub fn chat_id(&self) -> Result<i64> {
        self.update.chat_id().ok_or(Error::MissingContext("chat"))
    }
    /// Ищите зависимость от приложения по типу.
    ///
    /// # Возвращаемое значение
    ///
    /// Ссылка на зарегистрированную зависимость указанного типа.
    pub fn state<T: Send + Sync + 'static>(&self) -> Result<State<T>> {
        self.state.get()
    }
    /// Возвращает парсированные маркеры аргументов для текущей команды.
    ///
    /// # Возвращаемое значение
    ///
    /// Разборщик позиционных аргументов и флагов текущей команды.
    pub fn arguments(&self) -> Arguments {
        Arguments::new(self.arguments.to_vec())
    }
    /// Парсирует именуемый захват обратного вызова как запрашиваемый тип аргумента.
    ///
    /// # Параметры
    ///
    /// - `name` — имя захвата из шаблона callback-запроса.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение захвата, разобранное в запрошенный тип.
    pub fn variable<T: FromArgument>(&self, name: &str) -> Result<T> {
        T::from_argument(
            self.variables
                .get(name)
                .ok_or_else(|| Error::Argument(format!("missing callback variable {name}")))?,
        )
    }
    /// Отправляет текст в чат текущего обновления и сохраняет тему.
    ///
    /// # Параметры
    ///
    /// - `text` — текст ответа.
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение, созданное Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если в обновлении нет чата или Telegram отклонил запрос.
    pub async fn reply(&self, text: impl Into<String>) -> Result<Message> {
        let mut request = SendMessage::new(text.into()).chat_id(self.chat_id()?);
        if let Some(thread) = self.message().and_then(|m| m.message_thread_id) {
            request = request.message_thread_id(thread);
        }
        Ok(self.bot.execute(request).await?)
    }
    /// Заменяет текущий текст сообщения, включая встроенные сообщения обратного вызова.
    ///
    /// # Параметры
    ///
    /// - `text` — новый текст сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после успешного редактирования сообщения Telegram.
    pub async fn edit(&self, text: impl Into<String>) -> Result<()> {
        if let Some(id) = self
            .update
            .callback_query
            .as_ref()
            .and_then(|q| q.inline_message_id.as_ref())
        {
            crate::api::meta::expect_true(
                self.bot.edit_inline_message_text(id, text).await?,
                "editMessageText",
            )?;
        } else {
            let message = self.message().ok_or_else(|| {
                Error::MissingContext(
                    if self
                        .update
                        .callback_query
                        .as_ref()
                        .and_then(|q| q.message.as_ref())
                        .is_some()
                    {
                        "accessible message"
                    } else {
                        "message"
                    },
                )
            })?;
            if message.date == 0 {
                return Err(Error::MissingContext("accessible message"));
            }
            self.bot
                .edit_message_text(message.chat.id, message.message_id, text)
                .await?;
        }
        Ok(())
    }
    /// Подтверждает обработку текущего callback-запроса.
    ///
    /// # Параметры
    ///
    /// - `text` — необязательный текст уведомления для пользователя.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил ответ на запрос callback.
    pub async fn answer_callback(&self, text: Option<&str>) -> Result<()> {
        let query = self
            .update
            .callback_query
            .as_ref()
            .ok_or(Error::MissingContext("callback query"))?;
        crate::api::meta::expect_true(
            self.bot.answer_callback_query(&query.id, text).await?,
            "answerCallbackQuery",
        )?;
        Ok(())
    }
    /// Доступ к типизированной сессии, выбранной сконфигурированной сессией. Требуется `fsm`.
    ///
    /// # Возвращаемое значение
    ///
    /// Типизированная ссылка на сессию текущего пользователя с учётом области сессий.
    #[cfg(feature = "fsm")]
    pub fn session<T>(&self) -> Result<Session<T>> {
        Ok(Session::new(
            self.sessions.clone(),
            SessionKey {
                chat_id: if self.sessions.scope() == crate::fsm::SessionScope::User {
                    self.chat_id().unwrap_or(0)
                } else {
                    self.chat_id()?
                },
                user_id: self.user_id()?,
            },
        ))
    }
}

/// Преобразует значение между типами через сериализацию и десериализацию.
///
/// # Параметры
///
/// - `value` — значение, которое сериализуется перед преобразованием.
///
/// # Возвращаемое значение
///
/// Значение типа `T`, полученное через сериализацию и десериализацию.
fn transcode<T: serde::de::DeserializeOwned>(value: &impl serde::Serialize) -> Result<T> {
    let bytes = serde_json::to_vec(value).map_err(|e| Error::Argument(e.to_string()))?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Argument(e.to_string()))
}
