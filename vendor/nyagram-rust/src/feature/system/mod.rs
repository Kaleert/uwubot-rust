//! Отправляйте и обновляйте действия чата Telegram.

use crate::{
    api::{methods::SendChatAction, Bot},
    *,
};
use std::{future::Future, time::Duration};
/// Отправляет индикаторы активности, такие как типизация, когда работает обработчик.
pub struct ChatActionService {
    /// Клиент для отправки действий чата.
    bot: Bot,
    /// Интервал повторной отправки действия.
    period: Duration,
}
impl ChatActionService {
    /// Пользуется поставленным клиентом и четырехсекундной задержкой обновления.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, через который выполняются запросы.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис отправки индикатора активности для указанного бота.
    pub fn new(bot: Bot) -> Self {
        Self {
            bot,
            period: Duration::from_secs(4),
        }
    }
    /// Продлевает действие, пока поставленные работы находятся на рассмотрении.
    ///
    /// Сбои в доставке регистрируются. Результат исходит из будущего работы.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `action` — индикатор активности Telegram, например набор текста.
    /// - `work` — асинхронная задача, пока выполняется индикация действия.
    ///
    /// # Возвращаемое значение
    ///
    /// Результат асинхронной задачи после прекращения индикации действия.
    pub async fn during<T>(
        &self,
        chat_id: i64,
        action: &str,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let actions = async {
            loop {
                if let Err(error) = self.send(chat_id, action).await {
                    tracing::debug!(%error,"chat action failed");
                }
                tokio::time::sleep(self.period).await;
            }
        };
        tokio::pin!(work);
        tokio::pin!(actions);
        tokio::select! {result=&mut work=>result,_=&mut actions=>unreachable!()}
    }
}
/// Сброс охранника отменяет повторяющееся действие и освобождает своего клиента.
#[must_use = "keep the guard alive while the chat action is needed"]
pub struct ChatActionGuard(
    /// Задача, которая периодически отправляет действие чата.
    Option<tokio::task::JoinHandle<()>>,
);
impl Drop for ChatActionGuard {
    fn drop(&mut self) {
        if let Some(task) = &self.0 {
            task.abort();
        }
    }
}
impl ChatActionGuard {
    /// Останавливает фоновую отправку действия и дожидается завершения задачи.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, когда задача завершилась или была отменена штатно.
    pub async fn stop(mut self) -> Result<()> {
        if let Some(task) = self.0.take() {
            task.abort();
            match task.await {
                Ok(()) => {}
                Err(error) if error.is_cancelled() => {}
                Err(error) => return Err(Error::Task(error.to_string())),
            }
        }
        Ok(())
    }
}
impl ChatActionService {
    /// Отправляет один индикатор активности и возвращает подтверждение Telegram.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `action` — индикатор активности Telegram, например набор текста.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn send(&self, chat: i64, action: impl Into<String>) -> Result<bool> {
        Ok(self
            .bot
            .execute(SendChatAction::new(chat.into(), action.into()))
            .await?)
    }
    /// Один раз отправляет печатающий индикатор.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn typing(&self, chat: i64) -> Result<bool> {
        self.send(chat, "typing").await
    }
    /// Отправляет один раз индикатор загрузки фотографии.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn upload_photo(&self, chat: i64) -> Result<bool> {
        self.send(chat, "upload_photo").await
    }
    /// Один раз отправляет индикатор записи голоса.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn record_voice(&self, chat: i64) -> Result<bool> {
        self.send(chat, "record_voice").await
    }
    /// Начинает обновление фона и возвращает охранника, контролирующего его жизнь.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `action` — индикатор активности Telegram, например набор текста.
    ///
    /// # Возвращаемое значение
    ///
    /// Объект управления фоновой задачей. Его освобождение прекращает отправку действия.
    pub fn start(&self, chat: i64, action: impl Into<String>) -> ChatActionGuard {
        let action = action.into();
        let service = Self {
            bot: self.bot.clone(),
            period: self.period,
        };
        ChatActionGuard(Some(tokio::spawn(async move {
            loop {
                if let Err(error) = service.send(chat, action.as_str()).await {
                    tracing::debug!(%error,"chat action failed");
                }
                tokio::time::sleep(service.period).await;
            }
        })))
    }
}
