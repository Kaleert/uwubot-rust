use crate::{
    api::{
        Bot, ChatId,
        {methods::*, objects::ForumTopic},
    },
    *,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};
use tokio::sync::RwLock;
/// Хранит идентификаторы темы по чату и названию темы.
pub trait TopicIdCache: Send + Sync + 'static {
    /// Ищите название темы в указанном чате.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `name` — имя темы форума.
    ///
    /// # Возвращаемое значение
    ///
    /// Задача поиска. Возвращает идентификатор темы или `None`, если записи нет.
    fn get(&self, chat_id: i64, name: String) -> BoxFuture<Result<Option<i64>>>;
    /// Хранит или заменяет идентификатор для названия темы.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `name` — имя темы форума.
    /// - `topic_id` — идентификатор темы в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Задача записи или замены идентификатора темы. При успешной записи возвращает `Ok(())`.
    fn set(&self, chat_id: i64, name: String, topic_id: i64) -> BoxFuture<Result<()>>;
    /// Удалите каждое кэшированное имя для идентификатора темы в указанном чате.
    ///
    /// # Параметры
    ///
    /// - `chat_id` — числовой идентификатор или имя целевого чата, если метод принимает оба формата.
    /// - `topic_id` — идентификатор темы в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Задача удаления кэшированных имён темы. При успешном завершении возвращает `Ok(())`.
    fn remove(&self, chat_id: i64, topic_id: i64) -> BoxFuture<Result<()>>;
}
/// Процессно-локальный кэш темы, разделяемый клонами.
///
/// При вместимости вставка нового имени вытесняет произвольную запись.
#[derive(Clone, Default)]
pub struct InMemoryTopicIdCache(
    /// Общая таблица известных идентификаторов тем.
    Arc<RwLock<HashMap<(i64, String), i64>>>,
);
impl TopicIdCache for InMemoryTopicIdCache {
    fn get(&self, chat_id: i64, name: String) -> BoxFuture<Result<Option<i64>>> {
        let cache = self.clone();
        Box::pin(async move { Ok(cache.0.read().await.get(&(chat_id, name)).copied()) })
    }
    fn remove(&self, chat_id: i64, topic_id: i64) -> BoxFuture<Result<()>> {
        let cache = self.clone();
        Box::pin(async move {
            cache
                .0
                .write()
                .await
                .retain(|(chat, _), id| *chat != chat_id || *id != topic_id);
            Ok(())
        })
    }
    fn set(&self, chat_id: i64, name: String, topic_id: i64) -> BoxFuture<Result<()>> {
        let cache = self.clone();
        Box::pin(async move {
            let mut items = cache.0.write().await;
            let key = (chat_id, name);
            if let Some(current) = items.get_mut(&key) {
                *current = topic_id;
                return Ok(());
            }
            if items.len() >= 4096 {
                if let Some(key) = items.keys().next().cloned() {
                    items.remove(&key);
                }
            }
            items.insert(key, topic_id);
            Ok(())
        })
    }
}
/// Управляет темами форума через Telegram и кэш-память.
///
/// Мутации обновляют кэш после того, как Telegram подтверждает их. Поэтому ошибки кэша могут следовать за
/// успешным изменением на Telegram.
pub struct TopicService {
    /// Клиент Telegram для работы с темами.
    bot: Bot,
    /// Хранилище ранее найденных или созданных тем.
    cache: Arc<dyn TopicIdCache>,
    /// Отдельные блокировки для чатов, чьи темы сейчас обрабатываются.
    locks: Mutex<HashMap<i64, Weak<tokio::sync::Mutex<()>>>>,
}
impl TopicService {
    /// Создает сервис, поддерживаемый поставляемым кэшем.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, через который выполняются запросы.
    /// - `cache` — хранилище идентификаторов тем форума.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис тем форума с указанным кэшем.
    pub fn new(bot: Bot, cache: impl TopicIdCache) -> Self {
        Self {
            bot,
            cache: Arc::new(cache),
            locks: Mutex::default(),
        }
    }
    /// Получает блокировку чата для последовательной работы с его темами.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    ///
    /// # Возвращаемое значение
    ///
    /// Блокировка операций с темами чата до освобождения результата.
    async fn lock_chat(&self, chat: i64) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self.locks.lock().unwrap_or_else(|error| error.into_inner());
            locks.retain(|_, lock| lock.strong_count() > 0);
            crate::util::compact_map(&mut locks);
            let lock = locks
                .get(&chat)
                .and_then(Weak::upgrade)
                .unwrap_or_else(|| Arc::new(tokio::sync::Mutex::new(())));
            locks.insert(chat, Arc::downgrade(&lock));
            lock
        };
        lock.lock_owned().await
    }
    /// Возвращает кэшированный идентификатор темы или создает тему и хранит свой идентификатор.
    /// Параллельные промахи в одном чате сериализуются в этом случае.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `name` — имя темы форума.
    ///
    /// # Возвращаемое значение
    ///
    /// Идентификатор существующей или созданной темы.
    pub async fn get_or_create(&self, chat: i64, name: impl Into<String>) -> Result<i64> {
        let name = name.into();
        if let Some(id) = self.cache.get(chat, name.clone()).await? {
            return Ok(id);
        }
        let _guard = self.lock_chat(chat).await;
        if let Some(id) = self.cache.get(chat, name.clone()).await? {
            return Ok(id);
        }
        let topic: ForumTopic = self
            .bot
            .execute(CreateForumTopic::new(ChatId::Id(chat), name.clone()))
            .await?;
        self.cache.set(chat, name, topic.message_thread_id).await?;
        Ok(topic.message_thread_id)
    }
    /// Закрывает тему. Уже закрытая тема считается успешной.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `topic` — идентификатор темы в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию с темой.
    pub async fn close(&self, chat: i64, topic: i64) -> Result<()> {
        let result = self
            .bot
            .execute(
                CloseForumTopic::default()
                    .chat_id(chat)
                    .message_thread_id(topic),
            )
            .await;
        match result {
            Ok(value) => crate::api::meta::expect_true(value, "closeForumTopic")?,
            Err(crate::api::Error::Telegram { description, .. })
                if description.contains("TOPIC_NOT_MODIFIED") => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
    /// Уже открытая тема считается успешной.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `topic` — идентификатор темы в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию с темой.
    pub async fn reopen(&self, chat: i64, topic: i64) -> Result<()> {
        let result = self
            .bot
            .execute(
                ReopenForumTopic::default()
                    .chat_id(chat)
                    .message_thread_id(topic),
            )
            .await;
        match result {
            Ok(value) => crate::api::meta::expect_true(value, "reopenForumTopic")?,
            Err(crate::api::Error::Telegram { description, .. })
                if description.contains("TOPIC_NOT_MODIFIED") => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }
    /// Удалите тему и аннулируйте ее кэшированные имена после подтверждения.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `topic` — идентификатор темы в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию с темой.
    pub async fn delete(&self, chat: i64, topic: i64) -> Result<()> {
        let _guard = self.lock_chat(chat).await;
        self.bot
            .execute_true(
                DeleteForumTopic::default()
                    .chat_id(chat)
                    .message_thread_id(topic),
            )
            .await?;
        self.cache.remove(chat, topic).await?;
        Ok(())
    }
}
impl TopicService {
    /// Создает тему и кэширует возвращенный идентификатор потока под своим именем.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `name` — имя темы форума.
    /// - `color` — цвет значка темы форума Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Тема форума, созданная Telegram.
    pub async fn create(
        &self,
        chat: i64,
        name: impl Into<String>,
        color: Option<i64>,
    ) -> Result<ForumTopic> {
        let name = name.into();
        let _guard = self.lock_chat(chat).await;
        let mut request = CreateForumTopic::new(chat.into(), name.clone());
        if let Some(color) = color {
            request = request.icon_color(color);
        }
        let topic = self.bot.execute(request).await?;
        self.cache.set(chat, name, topic.message_thread_id).await?;
        Ok(topic)
    }
    /// Опущенное или пустое имя сохраняет кэшированное имя.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `topic` — идентификатор темы в указанном чате.
    /// - `name` — новое имя темы, если оно передано.
    /// - `custom_emoji_id` — необязательный идентификатор пользовательского эмодзи для значка темы.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию с темой.
    pub async fn edit(
        &self,
        chat: i64,
        topic: i64,
        name: Option<String>,
        custom_emoji_id: Option<String>,
    ) -> Result<()> {
        let _guard = self.lock_chat(chat).await;
        let mut request = EditForumTopic::new(chat.into(), topic);
        if let Some(name) = &name {
            request = request.name(name.clone());
        }
        if let Some(emoji) = custom_emoji_id {
            request = request.icon_custom_emoji_id(emoji);
        }
        self.bot.execute_true(request).await?;
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            self.cache.remove(chat, topic).await?;
            self.cache.set(chat, name, topic).await?;
        }
        Ok(())
    }
    /// Отключает все сообщения в теме. Ложный результат Telegram возвращается как ошибка.
    ///
    /// # Параметры
    ///
    /// - `chat` — идентификатор чата, к которому относится операция.
    /// - `topic` — идентификатор темы в указанном чате.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию с темой.
    pub async fn unpin_all(&self, chat: i64, topic: i64) -> Result<()> {
        self.bot
            .execute_true(UnpinAllForumTopicMessages::new(chat.into(), topic))
            .await?;
        Ok(())
    }
}
