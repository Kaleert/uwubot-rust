mod cards;
mod config;
mod controllers;
mod menu;
mod messages;
mod parser;
mod schedule;
mod storage;
mod updater;

use config::Config;
use controllers::{
    BroadcastController, DiagnosticsController, ScheduleController, SettingsController,
};
use nyagram::prelude::*;
use std::time::Duration;
use storage::Storage;
use updater::RefreshLock;

fn register_controllers(app: Nyagram) -> Nyagram {
    app.permission_checker(controllers::has_permission)
        .controller(ScheduleController)
        .controller(SettingsController)
        .controller(BroadcastController)
        .controller(DiagnosticsController)
        .controller(menu::MenuController)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let action = std::env::args().nth(1);
    let config = Config::load()?;
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let database_url = config.database_url()?;
    let db = Storage::connect(&database_url).await?;
    if action.as_deref() == Some("--check-db") {
        db.stats().await?;
        db.lessons().await?;
        db.aliases(0).await?;
        db.menu_schema().await?;
        println!("MariaDB connection and schema verified");
        return Ok(());
    }
    if action.as_deref() == Some("--refresh-schedule") {
        println!(
            "{}",
            updater::refresh(&db, &config.nyagram.schedule_url, None, false).await?
        );
        return Ok(());
    }
    anyhow::ensure!(
        !config.nyagram.bot_token.trim().is_empty(),
        "Set the test bot token in config.yml before starting polling"
    );
    db.menu_schema().await?;
    if let Some(week) = menu::live(&db).await? {
        db.remember_week(&week, true).await?;
    }
    let schedule_db = db.clone();
    let interval = config.nyagram.scheduler.check_interval.max(60_000);
    let schedule_url = config.nyagram.schedule_url.clone();
    let bot = Bot::with_base_url(&config.nyagram.bot_token, &config.nyagram.api_url)?;
    let updater_bot = bot.clone();
    let archive_db = db.clone();
    let archive_url = schedule_url.clone();
    tokio::spawn(async move {
        if let Err(error) = updater::backfill(&archive_db, &archive_url).await {
            tracing::warn!("Не удалось загрузить архив расписания: {error:#}");
        }
    });
    let reminder_db = db.clone();
    let reminder_bot = bot.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(30));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(error) = menu::send_reminders(&reminder_db, &reminder_bot).await {
                tracing::warn!("Проверка напоминаний завершилась ошибкой: {error:#}");
            }
        }
    });
    let lock = RefreshLock::default();
    let background_lock = lock.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(interval));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            let _guard = background_lock.mutex.lock().await;
            match updater::refresh(&schedule_db, &schedule_url, Some(&updater_bot), false).await {
                Ok(message) => tracing::info!("{message}"),
                Err(error) => tracing::error!("Schedule update failed: {error:#}"),
            }
        }
    });
    let app = register_controllers(Nyagram::new(bot))
        .state(db)
        .state(config)
        .state(lock)
        .state(std::time::Instant::now());
    app.run().await?;
    Ok(())
}

#[cfg(test)]
mod teacher_tests {
    use super::*;
    use nyagram::api::{Chat, Message, User};

    #[tokio::test]
    async fn teacher_command_and_plain_name_reach_search() {
        // The handlers must reach their database dependency, without issuing Telegram requests.
        let app = register_controllers(Nyagram::new(Bot::new("1:test").unwrap()))
            .build()
            .unwrap();
        for (index, text) in ["/teacher рябцев", "Рябцев", "/teacher Рябцев Д.А."]
            .into_iter()
            .enumerate()
        {
            let id = index as i64 + 1;
            let update = Update::new(id).message(
                Message::new(id, 1, Chat::new(7, "private".into()))
                    .from(User::new(8, false, "Тест".into()))
                    .text(text),
            );
            assert!(
                matches!(app.dispatch(update).await, Err(Error::MissingState(name))
                if name == std::any::type_name::<Storage>()),
                "query: {text}"
            );
        }
    }

    #[test]
    fn main_menu_has_search_choices_and_settings() {
        let keyboard = menu::main_keyboard();
        let buttons: Vec<_> = keyboard
            .inline_keyboard
            .iter()
            .flatten()
            .map(|button| (button.callback_data.as_deref(), button.style.as_deref()))
            .collect();
        assert!(keyboard.inline_keyboard.iter().all(|row| row.len() == 2));
        assert_eq!(
            buttons,
            [
                (Some("uw:g:0:0:-"), Some("primary")),
                (Some("uw:t:0:0:-"), None),
                (Some("uw:r:0:0:-"), Some("success")),
                (Some("cmd:settings"), None),
            ]
        );
    }
}
