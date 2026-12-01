#[cfg(feature = "fsm")]
use super::registration::Registration;
use super::{user_id::UserId, user_service::UserService};
use nyagram::prelude::*;
use nyagram::InlineKeyboardBuilder;
use std::sync::Arc;

pub struct UserController {
    pub users: Arc<UserService>,
}
#[bot_controller]
impl UserController {
    #[command("/start", aliases = ["/hello"], description = "Приветствие и профиль")]
    async fn start(&self, ctx: Context, user: UserId) -> Result<()> {
        let visit = self.users.record_visit();
        let keyboard = InlineKeyboardBuilder::new()
            .row([InlineKeyboardButton::callback(
                "Мой профиль",
                format!("profile:open:{}", user.0),
            )])
            .build()?;
        ctx.bot
            .execute(
                SendMessage::new(format!("Привет! Это визит №{visit}.\nКоманды: /help"))
                    .chat_id(ctx.chat_id()?)
                    .reply_markup(keyboard),
            )
            .await?;
        Ok(())
    }
    #[command(
        "/greet",
        description = "Поздороваться; имя из нескольких слов заключай в кавычки"
    )]
    async fn greet(
        &self,
        ctx: Context,
        #[arg] name: String,
        #[flag(short = 'l')] loud: bool,
    ) -> Result<()> {
        let greeting = format!("Привет, {name}!");
        ctx.reply(if loud {
            greeting.to_uppercase()
        } else {
            greeting
        })
        .await?;
        Ok(())
    }
    #[command("/help", description = "Справка с учётом твоих прав")]
    async fn help(&self, ctx: Context) -> Result<()> {
        ctx.reply_help().await
    }

    #[command("/whoami", description = "Твой Telegram ID и уровень доступа")]
    async fn whoami(&self, ctx: Context, user: UserId) -> Result<()> {
        ctx.reply(format!(
            "ID: {}\nУровень: {}",
            user.0,
            self.users.level(user.0)
        ))
        .await?;
        Ok(())
    }
    #[command("/admin", description = "Команда администратора")]
    #[permission("demo.admin")]
    #[level(min = 10, max = 20)]
    async fn admin(&self, ctx: Context) -> Result<()> {
        ctx.reply("Доступ администратора подтверждён.").await?;
        Ok(())
    }

    #[command("/level", description = "Проверка уровня 10–20")]
    #[level(min = 10, max = 20)]
    async fn level(&self, ctx: Context) -> Result<()> {
        ctx.reply("Уровень доступа подходит.").await?;
        Ok(())
    }

    #[command("/denied", description = "Всегда закрытая команда")]
    #[permission("demo.denied")]
    async fn denied(&self, ctx: Context) -> Result<()> {
        ctx.reply("Эта строка не должна отправляться.").await?;
        Ok(())
    }

    #[command("/limited", description = "Лимит: два вызова за 10 секунд")]
    #[rate_limit(calls = 2, per = "10s")]
    async fn limited(&self, ctx: Context) -> Result<()> {
        ctx.reply("Вызов разрешён.").await?;
        Ok(())
    }

    #[command("/hidden", hidden = true, description = "Скрытая тестовая команда")]
    async fn hidden(&self, ctx: Context) -> Result<()> {
        ctx.reply("Команда работает, но скрыта из /help.").await?;
        Ok(())
    }

    #[command("/badbutton", description = "Проверка ответа на некорректный callback")]
    async fn badbutton(&self, ctx: Context) -> Result<()> {
        let keyboard = InlineKeyboardBuilder::new()
            .row([InlineKeyboardButton::callback(
                "Некорректный ID",
                "broken:not-a-number",
            )])
            .build()?;
        ctx.bot
            .execute(
                SendMessage::new("Нажми кнопку: ожидается уведомление об ошибке.".into())
                    .chat_id(ctx.chat_id()?)
                    .reply_markup(keyboard),
            )
            .await?;
        Ok(())
    }
    #[callback("profile:open:{id}")]
    async fn profile(&self, ctx: Context, user: UserId, #[var] id: i64) -> Result<()> {
        if id != user.0 {
            return ctx.answer_callback(Some("Это чужой профиль")).await;
        }
        ctx.answer_callback(None).await?;
        ctx.edit(format!("Твой профиль №{id}")).await
    }
    #[callback("broken:{id}")]
    async fn broken(&self, ctx: Context, #[var] id: i64) -> Result<()> {
        ctx.answer_callback(Some(&format!("ID: {id}"))).await
    }

    #[cfg(feature = "fsm")]
    #[command("/register", description = "Начать диалог регистрации")]
    async fn register(&self, ctx: Context, session: Session<Registration>) -> Result<()> {
        session.clear().await?;
        session.set_state(Registration::Name).await?;
        ctx.reply("Как тебя зовут? Отмена: /cancel").await?;
        Ok(())
    }
    #[cfg(feature = "fsm")]
    #[command("/cancel", description = "Сбросить диалог и данные сессии")]
    async fn cancel(&self, ctx: Context, session: Session<Registration>) -> Result<()> {
        session.clear().await?;
        ctx.reply("Диалог и данные сброшены.").await?;
        Ok(())
    }
    #[cfg(feature = "fsm")]
    #[command("/status", description = "Состояние и данные текущей сессии")]
    async fn status(&self, ctx: Context, session: Session<Registration>) -> Result<()> {
        let name: Option<String> = session.data("name").await?;
        let age: Option<u8> = session.data("age").await?;
        ctx.reply(format!(
            "Состояние: {:?}\nИмя: {name:?}\nВозраст: {age:?}",
            session.state().await?
        ))
        .await?;
        Ok(())
    }
    #[cfg(feature = "fsm")]
    #[state(Registration::Name)]
    async fn name(&self, ctx: Context, session: Session<Registration>) -> Result<()> {
        let Some(name) = ctx
            .text()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('/') && s.chars().count() <= 100)
        else {
            ctx.reply("Введи имя от 1 до 100 символов или /cancel.")
                .await?;
            return Ok(());
        };
        session.set_data("name", name).await?;
        session.set_state(Registration::Age).await?;
        ctx.reply("Сколько тебе лет?").await?;
        Ok(())
    }
    #[cfg(feature = "fsm")]
    #[state(Registration::Age)]
    async fn age(&self, ctx: Context, session: Session<Registration>) -> Result<()> {
        let Some(age) = ctx
            .text()
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|age| (1..=120).contains(age))
        else {
            ctx.reply("Введи возраст числом от 1 до 120 или /cancel.")
                .await?;
            return Ok(());
        };
        session.set_data("age", age).await?;
        session.set_state(Registration::Completed).await?;
        ctx.reply("Регистрация завершена! Проверь /status.").await?;
        Ok(())
    }
}
