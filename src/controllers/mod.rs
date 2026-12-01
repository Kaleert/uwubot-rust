mod broadcast;
mod diagnostics;
mod schedule;
mod settings;

pub use self::{
    broadcast::BroadcastController, diagnostics::DiagnosticsController,
    schedule::ScheduleController, settings::SettingsController,
};

use crate::config::Config;
use nyagram::{
    api::{self, methods::EditMessageText},
    prelude::*,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum FlowState {
    GroupInput,
    TeacherInput,
    MenuGroup,
    MenuTeacher,
    BroadcastMessage,
    BroadcastButtons,
    BroadcastPreview,
}

pub fn err(e: impl std::fmt::Display) -> nyagram::Error {
    nyagram::Error::Configuration(e.to_string())
}
pub async fn has_permission(ctx: Context, permission: String) -> Result<bool> {
    Ok(permission == "admin" && ctx.user_id()? == ctx.state::<Config>()?.nyagram.admin_id)
}

fn ignore_unchanged<T>(result: api::Result<T>) -> Result<()> {
    match result {
        Ok(_) => Ok(()),
        Err(api::Error::Telegram {
            code: 400,
            description,
            ..
        }) if description.contains("message is not modified") => Ok(()),
        Err(error) => Err(error.into()),
    }
}

async fn edit_at(
    ctx: &Context,
    id: i64,
    text: impl Into<String>,
    keyboard: InlineKeyboardMarkup,
) -> Result<()> {
    let request = EditMessageText::new()
        .text(text)
        .chat_id(ctx.chat_id()?)
        .message_id(id)
        .parse_mode("HTML")
        .reply_markup(keyboard);
    ignore_unchanged(ctx.bot.execute(request).await)
}

async fn edit_screen(
    ctx: &Context,
    text: impl Into<String>,
    keyboard: InlineKeyboardMarkup,
) -> Result<()> {
    let query = ctx
        .update
        .callback_query
        .as_deref()
        .ok_or(Error::MissingContext("callback query"))?;
    if let Some(id) = &query.inline_message_id {
        let request = EditMessageText::new()
            .text(text)
            .inline_message_id(id.clone())
            .parse_mode("HTML")
            .reply_markup(keyboard);
        return ignore_unchanged(ctx.bot.execute(request).await);
    }
    let message = ctx
        .message()
        .ok_or(Error::MissingContext("callback message"))?;
    edit_at(ctx, message.message_id, text, keyboard).await
}

fn back_row(route: &str) -> Vec<InlineKeyboardButton> {
    vec![InlineKeyboardButton::callback("🔙 Назад", route).style("primary")]
}
