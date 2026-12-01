use super::{nyagram_webhook_controller::router, WebhookConfig};
use crate::*;
use std::{future::Future, net::SocketAddr};
use tokio::net::TcpListener;

impl Nyagram {
    /// Постройте маршрутизатор без сетевых вызовов.Установите bot_username для сопоставления /command@bot.
    ///
    /// # Параметры
    ///
    /// - `config` — настройки пути, секрета и ограничений webhook.
    ///
    /// # Возвращаемое значение
    ///
    /// Маршрутизатор axum с обработчиком POST-запросов Telegram.
    pub fn webhook_router(self, config: WebhookConfig) -> Result<axum::Router> {
        let concurrency = self.concurrency;
        router(self.build()?, config, concurrency)
    }
    /// Обслуживайте простой HTTP за обратным прокси TLS. Регистрация в Webhook ясна.
    ///
    /// # Параметры
    ///
    /// - `bind` — локальный IP-адрес и порт для HTTP-сервера.
    /// - `config` — настройки пути, секрета и ограничений webhook.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после штатной остановки HTTP-сервера.
    pub async fn run_webhook(self, bind: SocketAddr, config: WebhookConfig) -> Result<()> {
        config.validate()?;
        let listener = TcpListener::bind(bind).await?;
        self.run_webhook_until(listener, config, async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                tracing::error!(%error, "cannot listen for Ctrl-C");
            }
        })
        .await
    }
    /// Обслуживает запросы на веб-хук на существующем слушателе до завершения будущего отключения.
    ///
    /// # Параметры
    ///
    /// - `listener` — открытый TCP-сокет, на котором запускается HTTP-сервер.
    /// - `config` — настройки пути, секрета и ограничений webhook.
    /// - `shutdown` — задача, завершение которой сигнализирует об остановке.
    ///
    /// # Возвращаемое значение
    ///
    /// Значение `Ok(())` после штатной остановки HTTP-сервера.
    pub async fn run_webhook_until(
        self,
        listener: TcpListener,
        config: WebhookConfig,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<()> {
        config.validate()?;
        let concurrency = self.concurrency;
        let bot = self.bot.clone();
        let mut dispatcher = self.build()?;
        if dispatcher.0.check_updates {
            crate::core::update_checker::start();
        }
        let mut shutdown = Box::pin(shutdown);
        if dispatcher.username_unset() {
            let me = tokio::select! { _ = &mut shutdown => return Ok(()), result = bot.get_me() => result? };
            dispatcher.set_username(me.username)?;
        }
        axum::serve(listener, router(dispatcher, config, concurrency)?)
            .with_graceful_shutdown(shutdown)
            .await?;
        Ok(())
    }
}
