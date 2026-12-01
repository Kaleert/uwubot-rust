mod command_tokenizer;
pub use command_tokenizer::tokenize;
mod help_generator;
pub use help_generator::HelpGenerator;
/// Строители для встроенных и ответных клавиатур.
pub mod keyboard;
pub use keyboard::InlineKeyboardBuilder;
pub mod pagination;
pub use pagination::{PageResult, Paginator};

/// Помощники для проверки сообщений Telegram.
pub mod message_utils;
/// Удаление и форматирование текста Telegram.
pub mod text_util;

/// Преобразовать отключающиеся обратные вызовы пользователей в ошибки диспетчера, не порождая задачу или
/// не выделяя другое упакованное будущее.
///
/// # Параметры
///
/// - `future` — асинхронная операция, выполняемая с перехватом паники.
///
/// # Возвращаемое значение
///
/// Результат задачи. Паника преобразуется в ошибку Nyagram.
pub(crate) async fn catch_user_panic<T>(
    future: impl std::future::Future<Output = crate::Result<T>>,
) -> crate::Result<T> {
    let mut future = std::pin::pin!(future);
    std::future::poll_fn(move |cx| {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| future.as_mut().poll(cx))) {
            Ok(result) => result,
            Err(payload) => {
                let message = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("non-string panic payload");
                std::task::Poll::Ready(Err(crate::Error::Task(format!(
                    "user callback panicked: {message}"
                ))))
            }
        }
    })
    .await
}

#[cfg(feature = "i18n")]
/// Локализованное форматирование на длительность.
pub mod time_util;
/// Выпустите большие распределения хеш-таблицы после всплеска активности, сохраняя небольшие таблицы
/// теплыми, чтобы избежать перераспределения для каждого обновления.
///
/// # Параметры
///
/// - `map` — таблица, выделенную ёмкость которой можно сократить.
pub(crate) fn compact_map<K: std::hash::Hash + Eq, V>(map: &mut std::collections::HashMap<K, V>) {
    if map.capacity() > 64 && map.len() < map.capacity() / 4 {
        map.shrink_to(map.len());
    }
}

#[cfg(test)]
mod collection_tests {
    #[test]
    fn compaction_releases_burst_capacity_and_preserves_live_entries() {
        let mut map: std::collections::HashMap<_, _> = (0..10_000).map(|n| (n, n * 2)).collect();
        let peak_capacity = map.capacity();
        map.retain(|key, _| *key < 10);
        super::compact_map(&mut map);
        assert!(map.capacity() < peak_capacity / 100);
        for n in 0..10 {
            assert_eq!(map.get(&n), Some(&(n * 2)));
        }
        map.clear();
        // A large, completely expired table should release all its buckets.
        map.reserve(10_000);
        super::compact_map(&mut map);
        assert_eq!(map.capacity(), 0);
    }
}
