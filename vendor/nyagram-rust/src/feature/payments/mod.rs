//! Счет, касса, доставка и помощники по оплате Stars.

use crate::{
    api::{
        Bot,
        {
            methods::*,
            objects::{LabeledPrice, Message},
        },
    },
    *,
};
/// Строит ценовые компоненты счета в самых маленьких единицах валюты.
///
/// Отрицательный компонент может представлять собой скидку. Для построения списка требуется положительная
/// сумма, а промежуточные суммы должны соответствовать `i64`.
pub struct PriceBuilder {
    /// Список составляющих цены счёта.
    prices: Vec<LabeledPrice>,
    /// Общая сумма в минимальных единицах валюты.
    total: i64,
}
impl Default for PriceBuilder {
    fn default() -> Self {
        Self::new()
    }
}
impl PriceBuilder {
    /// Начинается пустой прайс-лист с нулевой суммой.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель цены без позиций с начальной суммой 0.
    pub fn new() -> Self {
        Self {
            prices: Vec::new(),
            total: 0,
        }
    }
    /// Добавляет помеченную сумму. Пустые ярлыки и ошибки возврата полного переполнения.
    ///
    /// # Параметры
    ///
    /// - `label` — отображаемое название позиции цены.
    /// - `amount` — сумма в минимальных единицах валюты или в целых звёздах для XTR.
    ///
    /// # Возвращаемое значение
    ///
    /// Построитель с добавленной позицией и пересчитанной суммой.
    pub fn add(mut self, label: impl Into<String>, amount: i64) -> Result<Self> {
        let label = label.into();
        if label.is_empty() {
            return Err(Error::Configuration("price label is empty".into()));
        }
        self.total = self
            .total
            .checked_add(amount)
            .ok_or_else(|| Error::Configuration("price total overflow".into()))?;
        self.prices.push(LabeledPrice::new(label, amount));
        Ok(self)
    }
    /// Возвращает текущую сумму в наименьших единицах валюты.
    ///
    /// # Возвращаемое значение
    ///
    /// Текущая сумма всех позиций в минимальных единицах валюты.
    pub fn total(&self) -> i64 {
        self.total
    }
    /// Возвращает компоненты, если список не пуст, а его сумма положительна.
    ///
    /// # Возвращаемое значение
    ///
    /// Проверенный список ценовых позиций.
    pub fn build(self) -> Result<Vec<LabeledPrice>> {
        if self.prices.is_empty() || self.total <= 0 {
            return Err(Error::Configuration(
                "invoice needs a positive total".into(),
            ));
        }
        Ok(self.prices)
    }
}
/// Отправляет набранные счета-фактуры и ответы на запросы о проверке и доставке.
pub struct PaymentService {
    /// Клиент для вызовов платёжных методов Telegram.
    bot: Bot,
}
impl PaymentService {
    /// Создает сервис с указанным клиентом бота.
    ///
    /// # Параметры
    ///
    /// - `bot` — клиент Telegram, через который выполняются запросы.
    ///
    /// # Возвращаемое значение
    ///
    /// Сервис платежей, использующий переданный клиент.
    pub fn new(bot: Bot) -> Self {
        Self { bot }
    }
    /// Отправляет счет и возвращает сообщение Telegram.
    ///
    /// # Параметры
    ///
    /// - `request` — параметры отправки счёта в чат.
    ///
    /// # Возвращаемое значение
    ///
    /// Сообщение со счётом, отправленное Telegram.
    pub async fn invoice(&self, request: SendInvoice) -> Result<Message> {
        Ok(self.bot.execute(request).await?)
    }
    /// Создает общий счет-ссылку.
    ///
    /// # Параметры
    ///
    /// - `request` — параметры создания ссылки на счёт.
    ///
    /// # Возвращаемое значение
    ///
    /// Ссылка на счёт, созданная Telegram.
    pub async fn invoice_link(&self, request: CreateInvoiceLink) -> Result<String> {
        Ok(self.bot.execute(request).await?)
    }
    /// Подтверждает оформление заказа либо отклоняет его с указанной непустой причиной.
    /// Ответ Telegram со значением `false` возвращается как ошибка.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор запроса предварительной проверки заказа.
    /// - `error` — текст причины отказа, показанный покупателю.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию.
    pub async fn answer_pre_checkout(
        &self,
        id: impl Into<String>,
        error: Option<String>,
    ) -> Result<()> {
        let mut request = AnswerPreCheckoutQuery::default()
            .pre_checkout_query_id(id.into())
            .ok(error.is_none());
        if let Some(error) = error {
            request = request.error_message(error);
        }
        self.bot.execute_true(request).await?;
        Ok(())
    }
    /// Запрашивает возврат Stars и требует успешного подтверждения от Telegram.
    ///
    /// # Параметры
    ///
    /// - `user_id` — числовой идентификатор пользователя Telegram.
    /// - `charge_id` — идентификатор платежа в Telegram.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())`, если Telegram подтвердил операцию.
    pub async fn refund_stars(&self, user_id: i64, charge_id: impl Into<String>) -> Result<()> {
        self.bot
            .execute_true(
                RefundStarPayment::default()
                    .user_id(user_id)
                    .telegram_payment_charge_id(charge_id.into()),
            )
            .await?;
        Ok(())
    }
}
impl PriceBuilder {
    /// Создает однокомпонентный прайс-лист с положительной суммой.
    ///
    /// # Параметры
    ///
    /// - `label` — отображаемое название позиции цены.
    /// - `amount` — сумма в минимальных единицах валюты или в целых звёздах для XTR.
    ///
    /// # Возвращаемое значение
    ///
    /// Проверенный список с одной ценовой позицией.
    pub fn one(label: impl Into<String>, amount: i64) -> Result<Vec<LabeledPrice>> {
        Self::new().add(label, amount)?.build()
    }
    /// Создает прайс-лист для положительного количества звезд Telegram с использованием метки `XTR`.
    ///
    /// # Параметры
    ///
    /// - `amount` — сумма в минимальных единицах валюты или в целых звёздах для XTR.
    ///
    /// # Возвращаемое значение
    ///
    /// Список из одной ценовой позиции для оплаты звёздами Telegram.
    pub fn stars(amount: i64) -> Result<Vec<LabeledPrice>> {
        Self::one("XTR", amount)
    }
}
impl PaymentService {
    /// Принимает запрос на доставку по крайней мере с одним вариантом и возвращает подтверждение.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор запроса на доставку.
    /// - `options` — варианты доставки, доступные покупателю.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn answer_shipping(
        &self,
        id: impl Into<String>,
        options: Vec<crate::api::objects::ShippingOption>,
    ) -> Result<bool> {
        if options.is_empty() {
            return Err(Error::Configuration("shipping options are empty".into()));
        }
        Ok(self
            .bot
            .execute(AnswerShippingQuery::new(id.into(), true).shipping_options(options))
            .await?)
    }
    /// Отклоняет запрос на доставку по причине, связанной с клиентом.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор запроса на доставку.
    /// - `error` — текст причины отказа, показанный покупателю.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn reject_shipping(
        &self,
        id: impl Into<String>,
        error: impl Into<String>,
    ) -> Result<bool> {
        let error = error.into();
        if error.is_empty() {
            return Err(Error::Configuration(
                "shipping rejection needs an error message".into(),
            ));
        }
        Ok(self
            .bot
            .execute(AnswerShippingQuery::new(id.into(), false).error_message(error))
            .await?)
    }
}

impl PaymentService {
    /// Одобряет кассовый запрос и возвращает подтверждение Telegram.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор запроса предварительной проверки заказа.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn approve_pre_checkout(&self, id: impl Into<String>) -> Result<bool> {
        Ok(self
            .bot
            .execute(AnswerPreCheckoutQuery::new(id.into(), true))
            .await?)
    }
    /// Отклоняет кассовый запрос по причине, связанной с клиентом.
    ///
    /// # Параметры
    ///
    /// - `id` — идентификатор запроса предварительной проверки заказа.
    /// - `reason` — причина отказа, которую увидит пользователь.
    ///
    /// # Возвращаемое значение
    ///
    /// Логическое подтверждение операции от Telegram.
    pub async fn reject_pre_checkout(
        &self,
        id: impl Into<String>,
        reason: impl Into<String>,
    ) -> Result<bool> {
        Ok(self
            .bot
            .execute(AnswerPreCheckoutQuery::new(id.into(), false).error_message(reason))
            .await?)
    }
}
