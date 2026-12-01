use super::*;
use crate::{schedule::escape_html, storage::Storage};
use nyagram::api::methods::{CopyMessage, DeleteMessage, EditMessageReplyMarkup};

pub struct BroadcastController;

#[bot_controller]
impl BroadcastController {
    #[permission("admin")]
    #[command("/broadcast", description = "Рассылка по студентам")]
    async fn broadcast(
        &self,
        ctx: Context,
        session: Session<FlowState>,
        #[arg] filter: Option<String>,
    ) -> Result<()> {
        // No argument starts the original-style broadcast wizard.
        // Reply-based /broadcast ALL is retained as an explicit shortcut.
        let Some(filter) = filter else {
            session.start(FlowState::BroadcastMessage).await?;
            ctx.reply("Отправьте сообщение/пост для рассылки. /cancel — отмена")
                .await?;
            return Ok(());
        };
        let filter = match filter.to_uppercase().as_str() {
            "ALL" => "ALL",
            "HAS_GROUP" => "HAS_GROUP",
            "NO_GROUP" => "NO_GROUP",
            "NOTIFICATIONS_ON" => "NOTIFICATIONS_ON",
            _ => {
                ctx.reply(
                    "/broadcast ALL | HAS_GROUP | NO_GROUP | NOTIFICATIONS_ON (ответом на пост)",
                )
                .await?;
                return Ok(());
            }
        };
        let Some(source) = ctx.message().and_then(|m| m.reply_to_message.as_ref()) else {
            ctx.reply("Ответьте командой на сообщение для рассылки")
                .await?;
            return Ok(());
        };
        let count = run_broadcast(&ctx, source.chat.id, source.message_id, filter, None).await?;
        ctx.reply(format!("✅ Рассылка начата. Получателей: {count}"))
            .await?;
        Ok(())
    }

    #[permission("admin")]
    #[state(FlowState::BroadcastMessage)]
    async fn broadcast_message(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        let Some(message) = ctx.message() else {
            return Ok(());
        };
        session.set_data("bc_chat", message.chat.id).await?;
        session.set_data("bc_message", message.message_id).await?;
        broadcast_preview(&ctx, &session, true).await
    }
    #[permission("admin")]
    #[state(FlowState::BroadcastButtons)]
    async fn broadcast_buttons(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        let text = ctx.text().unwrap_or("");
        let mut buttons = Vec::new();
        for line in text.lines().filter(|s| !s.trim().is_empty()) {
            let Some((label, target)) = line.split_once(" - ") else {
                ctx.reply("Неправильный формат. Пример: Сайт - https://example.com")
                    .await?;
                return Ok(());
            };
            let label = label.trim();
            let target = target.trim();
            let button = if target.starts_with("https://") || target.starts_with("http://") {
                InlineKeyboardButton::new(label.to_owned()).url(target)
            } else {
                InlineKeyboardButton::callback(label, target)
            };
            buttons.push(vec![button]);
        }
        if buttons.is_empty() {
            ctx.reply("Кнопки не распознаны").await?;
            return Ok(());
        }
        session
            .set_data("bc_markup", InlineKeyboardMarkup::new(buttons))
            .await?;
        broadcast_preview(&ctx, &session, false).await
    }
    #[permission("admin")]
    #[callback("bc:toggle_filter")]
    async fn bc_toggle(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        let current: String = session
            .data("bc_filter")
            .await?
            .unwrap_or_else(|| "ALL".into());
        let next = match current.as_str() {
            "ALL" => "HAS_GROUP",
            "HAS_GROUP" => "NO_GROUP",
            "NO_GROUP" => "NOTIFICATIONS_ON",
            _ => "ALL",
        };
        session.set_data("bc_filter", next).await?;
        ctx.answer_callback(None).await?;
        broadcast_control(&ctx, &session).await
    }
    #[permission("admin")]
    #[callback("bc:edit:msg")]
    async fn bc_edit_message(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        remember_broadcast_control(&ctx, &session).await?;
        session.set_state(FlowState::BroadcastMessage).await?;
        ctx.answer_callback(None).await?;
        edit_screen(
            &ctx,
            "Отправьте новый пост",
            InlineKeyboardMarkup::new(vec![back_row("bc:back")]),
        )
        .await
    }
    #[permission("admin")]
    #[callback("bc:edit:btn")]
    async fn bc_edit_buttons(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        remember_broadcast_control(&ctx, &session).await?;
        session.set_state(FlowState::BroadcastButtons).await?;
        ctx.answer_callback(None).await?;
        edit_screen(
            &ctx,
            "Кнопки, по одной на строку: Название - https://example.com",
            InlineKeyboardMarkup::new(vec![back_row("bc:back")]),
        )
        .await
    }
    #[permission("admin")]
    #[callback("bc:back")]
    async fn bc_back(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        session.set_state(FlowState::BroadcastPreview).await?;
        ctx.answer_callback(None).await?;
        broadcast_control(&ctx, &session).await
    }
    #[permission("admin")]
    #[callback("bc:del:btn")]
    async fn bc_del_buttons(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        session
            .set_data("bc_markup", Option::<InlineKeyboardMarkup>::None)
            .await?;
        ctx.answer_callback(Some("Кнопки удалены")).await?;
        broadcast_preview(&ctx, &session, false).await
    }
    #[permission("admin")]
    #[callback("bc:start")]
    async fn bc_start(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        if session.state().await? != Some(FlowState::BroadcastPreview) {
            ctx.answer_callback(Some("Рассылка не настроена")).await?;
            return Ok(());
        }
        let chat: i64 = session.data("bc_chat").await?.unwrap_or(0);
        let message: i64 = session.data("bc_message").await?.unwrap_or(0);
        let filter: String = session
            .data("bc_filter")
            .await?
            .unwrap_or_else(|| "ALL".into());
        let markup: Option<InlineKeyboardMarkup> = session.data("bc_markup").await?.flatten();
        session.clear().await?;
        ctx.answer_callback(None).await?;
        let count = run_broadcast(&ctx, chat, message, &filter, markup).await?;
        edit_screen(
            &ctx,
            format!("✅ Рассылка начата. Получателей: {count}"),
            InlineKeyboardMarkup::default(),
        )
        .await
    }
    #[permission("admin")]
    #[callback("bc:cancel")]
    async fn bc_cancel(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        session.clear().await?;
        ctx.answer_callback(None).await?;
        edit_screen(
            &ctx,
            "🚫 Рассылка отменена",
            InlineKeyboardMarkup::default(),
        )
        .await
    }
}
async fn run_broadcast(
    ctx: &Context,
    source_chat: i64,
    source_message: i64,
    filter: &str,
    markup: Option<InlineKeyboardMarkup>,
) -> Result<usize> {
    let targets = ctx
        .state::<Storage>()?
        .chat_targets(filter)
        .await
        .map_err(err)?;
    let count = targets.len();
    let bot = ctx.bot.clone();
    let admin_chat = ctx.chat_id()?;
    tokio::spawn(async move {
        let mut good = 0;
        for chat in targets {
            let mut message = CopyMessage::new(chat.into(), source_chat.into(), source_message);
            if let Some(kb) = markup.clone() {
                message = message.reply_markup(kb);
            }
            if bot.execute(message).await.is_ok() {
                good += 1;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let _ = bot
            .execute(
                SendMessage::new(format!("📊 Рассылка: успешно {good} из {count}"))
                    .chat_id(admin_chat),
            )
            .await;
    });
    Ok(count)
}
fn broadcast_keyboard(filter: &str) -> InlineKeyboardMarkup {
    InlineKeyboardMarkup::new(vec![
        vec![
            InlineKeyboardButton::callback(format!("🎯 Аудитория: {filter}"), "bc:toggle_filter")
                .style("primary"),
        ],
        vec![
            InlineKeyboardButton::callback("📝 Изм. пост", "bc:edit:msg").style("primary"),
            InlineKeyboardButton::callback("⌨️ Кнопки", "bc:edit:btn").style("primary"),
        ],
        vec![InlineKeyboardButton::callback("🗑 Удал. кнопки", "bc:del:btn").style("danger")],
        vec![
            InlineKeyboardButton::callback("✅ ЗАПУСТИТЬ", "bc:start").style("success"),
            InlineKeyboardButton::callback("❌ Отмена", "bc:cancel").style("danger"),
        ],
    ])
}
async fn broadcast_control(ctx: &Context, session: &Session<FlowState>) -> Result<()> {
    let filter: String = session
        .data("bc_filter")
        .await?
        .unwrap_or_else(|| "ALL".into());
    let target_count = ctx
        .state::<Storage>()?
        .chat_targets(&filter)
        .await
        .map_err(err)?
        .len();
    let text = format!(
        "⚙️ <b>Управление рассылкой</b>\nФильтр: {} ({target_count} чел.)",
        escape_html(&filter)
    );
    let keyboard = broadcast_keyboard(&filter);
    if ctx.update.callback_query.is_some() {
        remember_broadcast_control(ctx, session).await?;
        edit_screen(ctx, text, keyboard).await
    } else if let Some(id) = session.data::<i64>("bc_control").await? {
        edit_at(ctx, id, text, keyboard).await
    } else {
        let control = ctx.reply_keyboard(text, keyboard).await?;
        session.set_data("bc_control", control.message_id).await
    }
}

async fn remember_broadcast_control(ctx: &Context, session: &Session<FlowState>) -> Result<()> {
    if let Some(message) = ctx.message() {
        session.set_data("bc_control", message.message_id).await?;
    }
    Ok(())
}

async fn broadcast_preview(
    ctx: &Context,
    session: &Session<FlowState>,
    new_post: bool,
) -> Result<()> {
    let chat: i64 = session.data("bc_chat").await?.unwrap_or(0);
    let message: i64 = session.data("bc_message").await?.unwrap_or(0);
    if chat == 0 || message == 0 {
        return Ok(());
    }
    let markup = session
        .data::<Option<InlineKeyboardMarkup>>("bc_markup")
        .await?
        .flatten();
    let preview = session.data::<i64>("bc_preview").await?;
    let chat_id = ctx.chat_id()?;
    if new_post {
        let mut request = CopyMessage::new(chat_id.into(), chat.into(), message);
        if let Some(keyboard) = markup {
            request = request.reply_markup(keyboard);
        }
        let copy = ctx.bot.execute(request).await?;
        session.set_data("bc_preview", copy.message_id).await?;
        if let Some(id) = preview {
            let _ = ctx
                .bot
                .execute(DeleteMessage::new(chat_id.into(), id))
                .await;
        }
    } else if let Some(id) = preview {
        let request = EditMessageReplyMarkup::new()
            .chat_id(chat_id)
            .message_id(id)
            .reply_markup(markup.unwrap_or_default());
        ignore_unchanged(ctx.bot.execute(request).await)?;
    }
    session.set_state(FlowState::BroadcastPreview).await?;
    broadcast_control(ctx, session).await
}
