use nyagram::prelude::*;
#[path = "controller/mod.rs"]
mod app;

#[tokio::main]
async fn main() -> Result<()> {
    let admin_id = std::env::var("NYAGRAM_ADMIN_ID")
        .ok()
        .map(|value| {
            value
                .parse::<i64>()
                .map_err(|_| Error::Configuration("NYAGRAM_ADMIN_ID must be an integer".into()))
        })
        .transpose()?;
    let token = std::env::var("TELEGRAM_BOT_TOKEN")
        .map_err(|_| Error::Configuration("set TELEGRAM_BOT_TOKEN".into()))?;
    app::application(Bot::new(token)?, admin_id).run().await
}
