use crate::{
    api::{methods::SendMessage, Bot, Error as ApiError, TelegramMethod},
    *,
};
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{sync::watch, task::JoinSet};
/// Счет доставки, собранный во время одной трансляции.
#[derive(Debug, Default, Clone)]
pub struct BroadcastReport {
    /// Количество реципиентов запланировано, подсчитывая повторные записи под первоначальным реципиентом.
    pub attempted: u64,
    /// Количество получателей, чьи запросы вернули успешный ответ.
    pub delivered: u64,
    /// Количество несостоявшихся получателей, в том числе заблокированных.
    pub failed: u64,
    /// Количество получателей, для которых Telegram вернул код 403.
    pub blocked: u64,
    /// Количество запланированных получателей остановилось до запроса или повторного запроса.
    pub cancelled: u64,
    /// Завершилось ли отключение в будущем до завершения трансляции.
    pub stopped: bool,
    /// Время от планирования начинается с завершения запланированных запросов.
    pub elapsed: Duration,
}
/// Получает синхронные обратные вызовы от координатора вещания.
pub trait BroadcastObserver: Send + Sync + 'static {
    /// Сообщает получатель, чей запрос вернул Telegram код 403.
    ///
    /// # Параметры
    ///
    /// - `_chat_id` — идентификатор чата, для которого доставка заблокирована.
    fn blocked(&self, _chat_id: i64) {}
    /// Отчитывается об окончательных подсчетах после окончания запланированных работ.
    ///
    /// # Параметры
    ///
    /// - `_report` — итоговые счётчики завершившейся рассылки.
    fn complete(&self, _report: &BroadcastReport) {}
}
impl BroadcastObserver for () {}
/// Расписание запросов Telegram с ограниченной параллелью и ставкой получателя.
#[derive(Clone)]
pub struct BroadcastManager {
    /// Клиент, через который отправляются сообщения рассылки.
    bot: Bot,
    /// Ограничение числа одновременно выполняемых отправок.
    concurrency: usize,
    /// Интервал между запусками отправок.
    interval: Duration,
    /// Допустимое число повторных попыток отправки.
    retries: usize,
    /// Необязательный получатель уведомлений о ходе рассылки.
    observer: Arc<dyn BroadcastObserver>,
}
impl BroadcastManager {
    /// Устанавливает максимальную параллель и плановых получателей в секунду.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, через который выполняются запросы.
    /// - `concurrency` — максимальное число одновременно выполняемых операций.
    /// - `per_second` — верхняя граница числа запусков отправки в секунду.
    ///
    /// # Возвращаемое значение
    ///
    /// Менеджер рассылки с указанными ограничениями частоты и параллельности.
    pub fn new(bot: Bot, concurrency: usize, per_second: u32) -> Result<Self> {
        if concurrency == 0 || concurrency > tokio::sync::Semaphore::MAX_PERMITS || per_second == 0
        {
            return Err(Error::Configuration(
                "broadcast concurrency and rate must be positive".into(),
            ));
        }
        let interval = Duration::from_secs_f64(1.0 / per_second as f64);
        if interval.is_zero() {
            return Err(Error::Configuration("broadcast rate is too high".into()));
        }
        Ok(Self {
            bot,
            concurrency,
            interval,
            retries: 3,
            observer: Arc::new(()),
        })
    }
    /// Устанавливает наблюдателя для заблокированных получателей и окончательного отчета.
    ///
    /// # Параметры
    ///
    /// - `observer` — получатель уведомлений о ходе рассылки.
    ///
    /// # Возвращаемое значение
    ///
    /// Менеджер рассылки с указанным наблюдателем.
    pub fn observer(mut self, observer: impl BroadcastObserver) -> Self {
        self.observer = Arc::new(observer);
        self
    }
    /// Устанавливает максимальное количество повторных попыток после явного ответа с ограничением
    /// скорости.
    ///
    /// # Параметры
    ///
    /// - `retries` — предел повторных попыток при ограничении частоты Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Менеджер рассылки с заданным пределом повторных попыток.
    pub fn retries(mut self, retries: usize) -> Result<Self> {
        if retries > 10 {
            return Err(Error::Configuration("broadcast retry limit is 10".into()));
        }
        self.retries = retries;
        Ok(self)
    }
    /// Отправляет одно и то же текстовое сообщение каждому запланированному получателю.
    ///
    /// # Параметры
    ///
    /// - `targets` — идентификаторы чатов, которым адресована рассылка.
    /// - `text` — текст сообщения рассылки.
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Отчёт о доставленных, заблокированных, неудачных и отменённых отправках.
    pub async fn text<I>(
        &self,
        targets: I,
        text: impl Into<Arc<str>>,
        shutdown: impl Future<Output = ()>,
    ) -> Result<BroadcastReport>
    where
        I: IntoIterator<Item = i64>,
    {
        let text = text.into();
        self.run(
            targets,
            move |chat| SendMessage::new(text.to_string()).chat_id(chat),
            shutdown,
        )
        .await
    }
    /// Потребляйте получателей лениво; сохраняйте максимум запросов / результатов `concurrency`. Запросы
    /// зарезервированы для явных ответов с ограничением скорости. Отключение прекращает планирование,
    /// отменяет ожидающие повторные запросы и ждет запросов HTTP в полете.
    ///
    /// # Параметры
    ///
    /// - `targets` — идентификаторы чатов, которым адресована рассылка.
    /// - `make` — функция, создающая запрос для идентификатора чата.
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Отчёт о доставленных, заблокированных, неудачных и отменённых отправках.
    pub async fn run<I, F, M>(
        &self,
        targets: I,
        make: F,
        shutdown: impl Future<Output = ()>,
    ) -> Result<BroadcastReport>
    where
        I: IntoIterator<Item = i64>,
        F: Fn(i64) -> M + Send + Sync + 'static,
        M: TelegramMethod + Send + Sync + 'static,
        M::Response: Send,
    {
        let make = Arc::new(make);
        let started = Instant::now();
        let mut report = BroadcastReport::default();
        let mut tasks = JoinSet::new();
        let mut targets = targets.into_iter();
        let (cancel, receiver) = watch::channel(false);
        let mut interval = tokio::time::interval(self.interval);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        tokio::pin!(shutdown);
        'schedule: loop {
            while tasks.len() >= self.concurrency {
                tokio::select! {biased;_=&mut shutdown=>{report.stopped=true;break 'schedule;},result=tasks.join_next()=>{if let Some(result)=result{self.record(&mut report,result);}}}
            }
            tokio::select! {biased;_=&mut shutdown=>{report.stopped=true;break;},_=interval.tick()=>{}}
            let Some(chat) = targets.next() else { break };
            report.attempted += 1;
            let bot = self.bot.clone();
            let make = make.clone();
            let retries = self.retries;
            let mut receiver = receiver.clone();
            tasks.spawn(async move{
                for attempt in 0..=retries{
                    if *receiver.borrow(){return(chat,Delivery::Cancelled);}
                    match bot.execute(make(chat)).await{
                        Ok(_)=>return(chat,Delivery::Delivered),
                        Err(ApiError::Telegram{code:429,retry_after,..}) if attempt<retries=>{let wait=retry_after.unwrap_or(1);if wait>3600{return(chat,Delivery::Failed);}tokio::select!{_=receiver.changed()=>return(chat,Delivery::Cancelled),_=tokio::time::sleep(Duration::from_secs(wait.max(1)))=>{}}},
                        Err(ApiError::Telegram{code:403,..})=>return(chat,Delivery::Blocked),
                        Err(_)=>return(chat,Delivery::Failed),
                    }
                }
                (chat,Delivery::Failed)
            });
        }
        if report.stopped {
            let _ = cancel.send(true);
        }
        while !tasks.is_empty() {
            let result = if report.stopped {
                tasks.join_next().await
            } else {
                tokio::select! {
                    biased;
                    _ = &mut shutdown => {
                        report.stopped = true;
                        let _ = cancel.send(true);
                        continue;
                    }
                    result = tasks.join_next() => result,
                }
            };
            if let Some(result) = result {
                self.record(&mut report, result);
            }
        }
        report.elapsed = started.elapsed();
        self.observer.complete(&report);
        Ok(report)
    }
    /// Учитывает результат очередной отправки в отчёте и уведомляет наблюдателя.
    ///
    /// # Параметры
    ///
    /// - `report` — изменяемый отчёт с накопленными счётчиками рассылки.
    /// - `result` — исход отправки для одного получателя.
    fn record(
        &self,
        report: &mut BroadcastReport,
        result: std::result::Result<(i64, Delivery), tokio::task::JoinError>,
    ) {
        match result {
            Ok((_, Delivery::Delivered)) => report.delivered += 1,
            Ok((chat, Delivery::Blocked)) => {
                report.failed += 1;
                report.blocked += 1;
                self.observer.blocked(chat);
            }
            Ok((_, Delivery::Cancelled)) => report.cancelled += 1,
            _ => report.failed += 1,
        }
    }
}
/// Результат рассылки для одного получателя.
enum Delivery {
    /// Сообщение успешно отправлено.
    Delivered,
    /// Telegram сообщил, что получателю нельзя доставить сообщение.
    Blocked,
    /// Попытки отправки завершились ошибкой.
    Failed,
    /// Доставка прервана сигналом отмены рассылки.
    Cancelled,
}
#[cfg(feature = "full-api")]
impl BroadcastManager {
    /// Передайте одно существующее сообщение каждому запланированному получателю.
    ///
    /// # Параметры
    ///
    /// - `targets` — идентификаторы чатов, которым адресована рассылка.
    /// - `from_chat` — идентификатор исходного чата.
    /// - `message_id` — идентификатор сообщения для рассылки в исходном чате.
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Отчёт о доставленных, заблокированных, неудачных и отменённых отправках.
    pub async fn forward<I>(
        &self,
        targets: I,
        from_chat: i64,
        message_id: i64,
        shutdown: impl Future<Output = ()>,
    ) -> Result<BroadcastReport>
    where
        I: IntoIterator<Item = i64>,
    {
        self.run(
            targets,
            move |chat| {
                crate::api::methods::ForwardMessage::new(chat.into(), from_chat.into(), message_id)
            },
            shutdown,
        )
        .await
    }
    /// Java BroadcastMessage: пересылайте оригинал или копируйте при добавлении кнопок.
    ///
    /// # Параметры
    ///
    /// - `targets` — идентификаторы чатов, которым адресована рассылка.
    /// - `from_chat` — идентификатор исходного чата.
    /// - `message_id` — идентификатор сообщения для рассылки в исходном чате.
    /// - `keyboard` — необязательная inline-клавиатура для отправки вместе с сообщением.
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Отчёт о доставленных, заблокированных, неудачных и отменённых отправках.
    pub async fn message<I>(
        &self,
        targets: I,
        from_chat: i64,
        message_id: i64,
        keyboard: Option<crate::api::objects::InlineKeyboardMarkup>,
        shutdown: impl Future<Output = ()>,
    ) -> Result<BroadcastReport>
    where
        I: IntoIterator<Item = i64>,
    {
        if keyboard.is_some() {
            self.copy(targets, from_chat, message_id, keyboard, shutdown)
                .await
        } else {
            self.forward(targets, from_chat, message_id, shutdown).await
        }
    }
    /// Копирует одно существующее сообщение для каждого запланированного получателя, необязательно
    /// добавляя клавиатуру.
    ///
    /// # Параметры
    ///
    /// - `targets` — идентификаторы чатов, которым адресована рассылка.
    /// - `from_chat` — идентификатор исходного чата.
    /// - `message_id` — идентификатор сообщения для рассылки в исходном чате.
    /// - `keyboard` — необязательная inline-клавиатура для отправки вместе с сообщением.
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Отчёт о доставленных, заблокированных, неудачных и отменённых отправках.
    pub async fn copy<I>(
        &self,
        targets: I,
        from_chat: i64,
        message_id: i64,
        keyboard: Option<crate::api::objects::InlineKeyboardMarkup>,
        shutdown: impl Future<Output = ()>,
    ) -> Result<BroadcastReport>
    where
        I: IntoIterator<Item = i64>,
    {
        self.run(
            targets,
            move |chat| {
                let mut request = crate::api::methods::CopyMessage::new(
                    chat.into(),
                    from_chat.into(),
                    message_id,
                );
                if let Some(keyboard) = &keyboard {
                    request = request.reply_markup(keyboard.clone());
                }
                request
            },
            shutdown,
        )
        .await
    }
}
