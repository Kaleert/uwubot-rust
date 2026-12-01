use nyagram::prelude::*;
use std::time::Duration;

#[command("/start", aliases = ["/hello"], description = "Say hello")]
async fn start(ctx: Context) -> Result<()> {
    ctx.bot
        .execute(
            SendMessage::new("Привет из Nyagram RS! 🦀".into())
                .chat_id(ctx.chat_id()?)
                .reply_markup(InlineKeyboardMarkup::new(vec![vec![
                    InlineKeyboardButton::callback("Профиль", "profile:open:42"),
                ]])),
        )
        .await?;
    Ok(())
}
#[command("/remind")]
async fn remind(
    ctx: Context,
    #[arg] duration: Duration,
    #[arg] text: String,
    #[flag(short = 's')] silent: bool,
) -> Result<()> {
    ctx.reply(format!(
        "Напоминание: {text}, через {duration:?}, silent={silent}"
    ))
    .await?;
    Ok(())
}
#[callback("profile:open:{id}")]
async fn profile(ctx: Context, #[var] id: i64) -> Result<()> {
    ctx.answer_callback(None).await?;
    ctx.edit(format!("Профиль №{id}")).await
}
#[tokio::main]
async fn main() -> Result<()> {
    Nyagram::from_env()?
        .command(start)
        .command(remind)
        .callback(profile)
        .run()
        .await
}
