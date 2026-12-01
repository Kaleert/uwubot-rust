use nyagram::prelude::*;

/// Explicit management of the same bot's webhook. No registration occurs on server startup.
#[tokio::main]
async fn main() -> Result<()> {
    let token = std::env::var("TELEGRAM_BOT_TOKEN")
        .map_err(|_| Error::Configuration("set TELEGRAM_BOT_TOKEN".into()))?;
    let bot = Bot::new(token)?;
    match std::env::args().nth(1).as_deref().unwrap_or("info") {
        "info" => {
            let info = bot.get_webhook_info().await?;
            println!("{info:#?}");
        }
        "set" => {
            let url = std::env::var("NYAGRAM_WEBHOOK_PUBLIC_URL")
                .map_err(|_| Error::Configuration("set NYAGRAM_WEBHOOK_PUBLIC_URL".into()))?;
            let secret = std::env::var("NYAGRAM_WEBHOOK_SECRET")
                .map_err(|_| Error::Configuration("set NYAGRAM_WEBHOOK_SECRET".into()))?;
            bot.set_webhook(url, secret).await?;
            println!("Webhook registered.");
        }
        "delete" => {
            bot.delete_webhook(false).await?;
            println!("Webhook deleted; pending updates preserved.");
        }
        _ => {
            return Err(Error::Configuration(
                "use webhook_manage [info|set|delete]".into(),
            ))
        }
    }
    Ok(())
}
