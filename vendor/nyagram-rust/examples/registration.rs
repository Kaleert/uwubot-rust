use nyagram::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
enum Registration {
    Name,
    Age,
}
#[command("/start")]
async fn start(ctx: Context, session: Session<Registration>) -> Result<()> {
    session.clear().await?;
    session.set_state(Registration::Name).await?;
    ctx.reply("Как тебя зовут?").await?;
    Ok(())
}
#[state(Registration::Name)]
async fn name(ctx: Context, session: Session<Registration>) -> Result<()> {
    let Some(text) = ctx.text() else {
        return Ok(());
    };
    session.set_data("name", text).await?;
    session.set_state(Registration::Age).await?;
    ctx.reply("Сколько тебе лет?").await?;
    Ok(())
}
#[state(Registration::Age)]
async fn age(ctx: Context, session: Session<Registration>) -> Result<()> {
    let Some(age) = ctx
        .text()
        .and_then(|t| t.parse::<u8>().ok())
        .filter(|n| *n > 0)
    else {
        ctx.reply("Введи возраст числом от 1 до 255.").await?;
        return Ok(());
    };
    let name: String = session.data("name").await?.unwrap_or_default();
    ctx.reply(format!("Готово, {name}! Возраст: {age}."))
        .await?;
    session.clear().await?;
    Ok(())
}
#[tokio::main]
async fn main() -> Result<()> {
    Nyagram::from_env()?
        .command(start)
        .command(name)
        .command(age)
        .run()
        .await
}
