use crate::{
    api::{
        methods::{AnswerCallbackQuery, SendMessage, SendMessageDraft},
        Message,
    },
    *,
};
impl Context {
    /// Отправляет HTML в текущий чат и тему.
    ///
    /// # Параметры
    ///
    /// - `text` — текст с поддерживаемой Telegram разметкой HTML.
    ///
    /// # Возвращаемое значение
    ///
    /// Отправленное сообщение.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn reply_html(&self, text: impl Into<String>) -> Result<Message> {
        self.reply_with(text, "HTML", None).await
    }
    /// Отправляет MarkdownV2 в текущий чат и тему.
    ///
    /// # Параметры
    ///
    /// - `text` — текст с разметкой MarkdownV2.
    ///
    /// # Возвращаемое значение
    ///
    /// Отправленное сообщение.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn reply_markdown(&self, text: impl Into<String>) -> Result<Message> {
        self.reply_with(text, "MarkdownV2", None).await
    }
    /// Отправляет HTML с inline-клавиатурой в текущий чат и тему.
    ///
    /// # Параметры
    ///
    /// - `text` — текст с разметкой HTML.
    /// - `keyboard` — клавиатура, прикрепляемая к сообщению.
    ///
    /// # Возвращаемое значение
    ///
    /// Отправленное сообщение с клавиатурой.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn reply_keyboard(
        &self,
        text: impl Into<String>,
        keyboard: crate::api::InlineKeyboardMarkup,
    ) -> Result<Message> {
        self.reply_with(text, "HTML", Some(keyboard)).await
    }
    /// Читает идентификатор темы из доступного сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Идентификатор темы или `None`, если он отсутствует.
    pub fn topic_id(&self) -> Option<i64> {
        self.message().and_then(|m| m.message_thread_id)
    }
    /// Проверяет, относится ли обновление к личному чату.
    ///
    /// # Возвращаемое значение
    ///
    /// `true`, если Telegram передал чат типа `private`.
    pub fn is_private_chat(&self) -> bool {
        self.update
            .event_chat()
            .is_some_and(|chat| chat.kind == "private")
    }
    /// Проверяет, относится ли обновление к группе.
    ///
    /// # Возвращаемое значение
    ///
    /// `true`, если Telegram передал чат типа `group` или `supergroup`.
    pub fn is_group_chat(&self) -> bool {
        self.update
            .event_chat()
            .is_some_and(|chat| matches!(chat.kind.as_str(), "group" | "supergroup"))
    }
    /// Отправляет текст с выбранной разметкой и необязательной клавиатурой в текущий чат и тему.
    ///
    /// # Параметры
    ///
    /// - `text` — текст сообщения.
    /// - `mode` — режим разметки Telegram, например `HTML` или `MarkdownV2`.
    /// - `keyboard` — необязательная inline-клавиатура.
    ///
    /// # Возвращаемое значение
    ///
    /// Отправленное сообщение.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn reply_with(
        &self,
        text: impl Into<String>,
        mode: impl Into<String>,
        keyboard: Option<crate::api::InlineKeyboardMarkup>,
    ) -> Result<Message> {
        let mut method = SendMessage::new(text.into())
            .chat_id(self.chat_id()?)
            .parse_mode(mode);
        if let Some(topic) = self.topic_id() {
            method = method.message_thread_id(topic);
        }
        if let Some(keyboard) = keyboard {
            method = method.reply_markup(keyboard);
        }
        Ok(self.bot.execute(method).await?)
    }
    /// Удаляет сообщение по идентификатору в текущем чате.
    ///
    /// # Параметры
    ///
    /// - `message_id` — идентификатор удаляемого сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение удаления от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn delete_message(&self, message_id: i64) -> Result<bool> {
        Ok(self.bot.delete_message(self.chat_id()?, message_id).await?)
    }
    /// Удаляет сообщение, связанное с текущим обновлением.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение удаления от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn delete_current_message(&self) -> Result<bool> {
        let message = self.message().ok_or(Error::MissingContext("message"))?;
        self.delete_message(message.message_id).await
    }
    /// Пытается удалить сообщение и записывает ошибку в журнал на уровне debug.
    ///
    /// # Параметры
    ///
    /// - `message_id` — идентификатор удаляемого сообщения.
    pub async fn delete_message_quietly(&self, message_id: i64) {
        if let Err(error) = self.delete_message(message_id).await {
            tracing::debug!(%error,"could not delete message");
        }
    }
    /// Устанавливает стандартную реакцию Telegram на текущее сообщение.
    ///
    /// # Параметры
    ///
    /// - `emoji` — эмодзи реакции.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение установки реакции от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn react(&self, emoji: impl Into<String>) -> Result<bool> {
        let message = self.message().ok_or(Error::MissingContext("message"))?;
        Ok(self
            .bot
            .set_message_reaction(message.chat.id, message.message_id, emoji.into())
            .await?)
    }
    /// Подтверждает нажатие inline-кнопки коротким уведомлением.
    ///
    /// # Параметры
    ///
    /// - `text` — текст уведомления.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение ответа на callback-запрос от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn answer_callback_toast(&self, text: impl Into<String>) -> Result<bool> {
        self.answer_callback_notification(text.into(), false).await
    }
    /// Подтверждает нажатие inline-кнопки модальным уведомлением.
    ///
    /// # Параметры
    ///
    /// - `text` — текст уведомления.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение ответа на callback-запрос от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn answer_callback_alert(&self, text: impl Into<String>) -> Result<bool> {
        self.answer_callback_notification(text.into(), true).await
    }
    /// Подтверждает нажатие кнопки и показывает короткое уведомление Telegram.
    ///
    /// # Параметры
    ///
    /// - `text` — текст уведомления о нажатии кнопки.
    /// - `show_alert` — показать модальное окно вместо короткого уведомления.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    async fn answer_callback_notification(&self, text: String, show_alert: bool) -> Result<bool> {
        let query = self
            .update
            .callback_query
            .as_ref()
            .ok_or(Error::MissingContext("callback query"))?;
        Ok(self
            .bot
            .execute(
                AnswerCallbackQuery::new(query.id.clone())
                    .text(text)
                    .show_alert(show_alert),
            )
            .await?)
    }
    /// Отправляет черновик в текущий личный чат и тему. Повторная отправка с тем же идентификатором обновляет черновик.
    ///
    /// # Параметры
    ///
    /// - `draft_id` — ненулевой идентификатор черновика.
    /// - `text` — текст для предварительного просмотра.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение отправки черновика от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn set_draft(&self, draft_id: i64, text: impl Into<String>) -> Result<bool> {
        let mut request = SendMessageDraft::new(self.chat_id()?, draft_id).text(text);
        if let Some(topic) = self.topic_id() {
            request = request.message_thread_id(topic);
        }
        Ok(self.bot.execute(request).await?)
    }
    /// Очищает текст черновика в текущем личном чате.
    ///
    /// # Параметры
    ///
    /// - `draft_id` — ненулевой идентификатор черновика.
    ///
    /// # Возвращаемое значение
    ///
    /// Подтверждение обновления черновика от Telegram.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn clear_draft(&self, draft_id: i64) -> Result<bool> {
        self.set_draft(draft_id, "").await
    }
}
#[cfg(feature = "full-api")]
impl Context {
    /// Пересылает текущее сообщение в другой чат.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата назначения.
    ///
    /// # Возвращаемое значение
    ///
    /// Пересланное сообщение в чате назначения.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn forward_to(&self, chat: i64) -> Result<crate::api::objects::Message> {
        let message = self.message().ok_or(Error::MissingContext("message"))?;
        Ok(self
            .bot
            .execute(crate::api::methods::ForwardMessage::new(
                chat.into(),
                message.chat.id.into(),
                message.message_id,
            ))
            .await?)
    }
    /// Копирует текущее сообщение в другой чат.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата назначения.
    ///
    /// # Возвращаемое значение
    ///
    /// Идентификатор нового сообщения в чате назначения.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn copy_to(&self, chat: i64) -> Result<crate::api::objects::MessageId> {
        let message = self.message().ok_or(Error::MissingContext("message"))?;
        Ok(self
            .bot
            .execute(crate::api::methods::CopyMessage::new(
                chat.into(),
                message.chat.id.into(),
                message.message_id,
            ))
            .await?)
    }
    /// Запрашивает сведения о бизнес-подключении текущего сообщения.
    ///
    /// # Возвращаемое значение
    ///
    /// Сведения о бизнес-подключении.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn business_connection(&self) -> Result<crate::api::objects::BusinessConnection> {
        let id = self
            .message()
            .and_then(|m| m.business_connection_id.as_deref())
            .ok_or(Error::MissingContext("business connection ID"))?;
        Ok(self
            .bot
            .execute(crate::api::methods::GetBusinessConnection::new(id.into()))
            .await?)
    }
    /// Заменяет медиа текущего сообщения или inline-сообщения, связанного с callback-запросом.
    ///
    /// # Параметры
    ///
    /// - `media` — новое медиа для сообщения.
    /// - `keyboard` — необязательная inline-клавиатура.
    ///
    /// # Возвращаемое значение
    ///
    /// Отредактированное сообщение либо `true` для inline-сообщения.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку при отсутствии нужных данных в обновлении или при сбое запроса Telegram.
    pub async fn edit_media(
        &self,
        media: crate::api::objects::InputMedia,
        keyboard: Option<crate::api::objects::InlineKeyboardMarkup>,
    ) -> Result<crate::api::MessageOrBoolean> {
        let mut request = crate::api::methods::EditMessageMedia::new(media);
        if let Some(id) = self
            .update
            .callback_query
            .as_ref()
            .and_then(|q| q.inline_message_id.as_ref())
        {
            request = request.inline_message_id(id.clone());
        } else {
            let message = self.message().ok_or(Error::MissingContext("message"))?;
            request = request
                .chat_id(message.chat.id)
                .message_id(message.message_id);
        }
        if let Some(keyboard) = keyboard {
            request = request.reply_markup(keyboard);
        }
        Ok(self.bot.execute(request).await?)
    }
}
