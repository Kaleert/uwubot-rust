//! Удобные методы для общих операций Telegram.
//!
//! Эти ярлыки используют ту же проверку и транспортировку, что и типизированные запросы. Используйте
//! [`Bot::execute`] непосредственно для многочастных загрузок и расширенных опций.
use crate::api::{
    methods::{
        CopyMessage, DeleteMessage, ForwardMessage, PinChatMessage, SendAudio, SendChatAction,
        SendDocument, SendPhoto, SendVideo, SetMessageReaction, UnpinChatMessage,
    },
    objects::ReactionTypeEmoji,
    Bot, ChatId, InputFile, Message, Result,
};

impl Bot {
    /// Удаляет сообщение и возвращает подтверждение Telegram.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата с сообщением.
    /// - `message_id` — идентификатор сообщения в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn delete_message(
        &self,
        chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<bool> {
        self.execute(DeleteMessage::new(chat_id.into(), message_id))
            .await
    }
    /// Пересылает сообщение и возвращает новое сообщение в чате назначения.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата назначения.
    /// - `from_chat_id` — идентификатор исходного чата.
    /// - `message_id` — идентификатор сообщения в исходном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Пересланное сообщение в чате назначения.
    pub async fn forward_message(
        &self,
        chat_id: impl Into<ChatId>,
        from_chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<Message> {
        self.execute(ForwardMessage::new(
            chat_id.into(),
            from_chat_id.into(),
            message_id,
        ))
        .await
    }
    /// Копирует сообщение и возвращает его идентификатор в чате назначения.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата назначения.
    /// - `from_chat_id` — идентификатор исходного чата.
    /// - `message_id` — идентификатор сообщения в исходном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Идентификатор копии сообщения в чате назначения.
    pub async fn copy_message(
        &self,
        chat_id: impl Into<ChatId>,
        from_chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<i64> {
        let result = self
            .execute(CopyMessage::new(
                chat_id.into(),
                from_chat_id.into(),
                message_id,
            ))
            .await?;
        Ok(result.message_id)
    }
    /// Отправляет единый индикатор активности, такой как `typing`.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `action` — индикатор активности Telegram, например набор текста.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn send_chat_action(
        &self,
        chat_id: impl Into<ChatId>,
        action: impl AsRef<str>,
    ) -> Result<bool> {
        self.execute(SendChatAction::new(
            chat_id.into(),
            action.as_ref().to_owned(),
        ))
        .await
    }
    /// Закрепляет сообщение в чате.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата с сообщением.
    /// - `message_id` — идентификатор сообщения в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn pin_chat_message(
        &self,
        chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<bool> {
        self.execute(PinChatMessage::new(chat_id.into(), message_id))
            .await
    }
    /// Открепляет сообщение в чате.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата с сообщением.
    /// - `message_id` — идентификатор сообщения в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn unpin_chat_message(
        &self,
        chat_id: impl Into<ChatId>,
        message_id: i64,
    ) -> Result<bool> {
        self.execute(UnpinChatMessage::new(chat_id.into()).message_id(message_id))
            .await
    }
    /// Устанавливает одну стандартную реакцию эмодзи на сообщение.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — идентификатор чата с сообщением.
    /// - `message_id` — идентификатор сообщения в указанном чате.
    /// - `emoji` — эмодзи, которое будет установлено как реакция.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn set_message_reaction(
        &self,
        chat_id: impl Into<ChatId>,
        message_id: i64,
        emoji: impl AsRef<str>,
    ) -> Result<bool> {
        let reaction = ReactionTypeEmoji::new(emoji.as_ref().to_owned());
        self.execute(
            SetMessageReaction::new(chat_id.into(), message_id).reaction(vec![reaction.into()]),
        )
        .await
    }
    /// Отправьте фотографию с помощью Telegram file_id или удаленного HTTP(S) URL (не локальная
    /// загрузка).
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `file_id` — идентификатор файла Telegram или URL HTTP(S).
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение, которое Telegram создал в целевом чате.
    pub async fn send_photo_by_id(
        &self,
        chat_id: impl Into<ChatId>,
        file_id: impl Into<String>,
    ) -> Result<Message> {
        self.execute(SendPhoto::new(InputFile::reference(file_id)).chat_id(chat_id))
            .await
    }
    /// Отправить документ по Telegram file_id или удаленному HTTP(S) URL (не локальная загрузка).
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `file_id` — идентификатор файла Telegram или URL HTTP(S).
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение, которое Telegram создал в целевом чате.
    pub async fn send_document_by_id(
        &self,
        chat_id: impl Into<ChatId>,
        file_id: impl Into<String>,
    ) -> Result<Message> {
        self.execute(SendDocument::new(InputFile::reference(file_id)).chat_id(chat_id))
            .await
    }
    /// Отправляет аудио по идентификатору файла Telegram или URL-адресу HTTP(S).
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `file_id` — идентификатор файла Telegram или URL HTTP(S).
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение, которое Telegram создал в целевом чате.
    pub async fn send_audio_by_id(
        &self,
        chat_id: impl Into<ChatId>,
        file_id: impl Into<String>,
    ) -> Result<Message> {
        self.execute(SendAudio::new(InputFile::reference(file_id)).chat_id(chat_id))
            .await
    }
    /// Отправляет видео по идентификатору файла Telegram или URL-адресу HTTP(S).
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `file_id` — идентификатор файла Telegram или URL HTTP(S).
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение, которое Telegram создал в целевом чате.
    pub async fn send_video_by_id(
        &self,
        chat_id: impl Into<ChatId>,
        file_id: impl Into<String>,
    ) -> Result<Message> {
        self.execute(SendVideo::new(InputFile::reference(file_id)).chat_id(chat_id))
            .await
    }
}
