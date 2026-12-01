use nyagram::{prelude::*, webhook::WebhookConfig};
#[path = "controller/mod.rs"]
mod app;

#[tokio::main]
async fn main() -> Result<()> {
    let token = std::env::var("TELEGRAM_BOT_TOKEN")
        .map_err(|_| Error::Configuration("set TELEGRAM_BOT_TOKEN".into()))?;
    let secret = std::env::var("NYAGRAM_WEBHOOK_SECRET")
        .map_err(|_| Error::Configuration("set NYAGRAM_WEBHOOK_SECRET".into()))?;
    let admin = std::env::var("NYAGRAM_ADMIN_ID")
        .ok()
        .map(|id| {
            id.parse::<i64>()
                .map_err(|_| Error::Configuration("NYAGRAM_ADMIN_ID must be an integer".into()))
        })
        .transpose()?;
    let bind = std::env::var("NYAGRAM_LISTEN")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()
        .map_err(|_| Error::Configuration("invalid NYAGRAM_LISTEN socket address".into()))?;
    app::application(Bot::new(token)?, admin)
        .run_webhook(bind, WebhookConfig::new("/telegram", secret)?)
        .await
}
