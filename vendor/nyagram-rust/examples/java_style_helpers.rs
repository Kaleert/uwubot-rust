//! Minimal Java-like helper usage. Run with `cargo run --example java_style_helpers`.
use nyagram::prelude::*;
use nyagram::InlineKeyboardBuilder;

#[command("/start", description = "Open menu")]
async fn start(ctx: Context) -> Result<()> {
    let keyboard = InlineKeyboardBuilder::create()
        .button("Profile", "profile:open")
        .url("Documentation", "https://core.telegram.org/bots/api")
        .end_row()
        .copy_button("Copy invite", "NYAGRAM")
        .build()?;
    ctx.reply_keyboard("<b>Hello!</b>", keyboard).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    Nyagram::from_env()?.command(start).run().await
}
