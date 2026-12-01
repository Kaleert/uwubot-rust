use crate::{
    cards,
    controllers::{err, FlowState},
    schedule::{self, Lesson},
    storage::{Favorite, MenuPreferences, Storage, Week},
};
use chrono::{Datelike, Days, NaiveDate, Timelike, Utc};
use nyagram::api::objects::media::InputMediaPhoto;
use nyagram::{
    api::{
        self,
        methods::{DeleteMessage, EditMessageMedia, EditMessageText, SendDocument, SendPhoto},
        InputFile,
    },
    prelude::*,
};
use std::{collections::BTreeSet, fmt::Write};

pub const WELCOME: &str =
    "<b>Расписание колледжа</b>\nНайдите пары по группе, преподавателю или кабинету.";
const GROUP: &str = "g";
const TEACHER: &str = "t";
const ROOM: &str = "r";
const LIMIT: usize = 3;
const PAGE_SIZE: usize = 8;
const ROOM_PAGE: usize = 24;

pub fn local_now() -> chrono::DateTime<chrono::FixedOffset> {
    Utc::now().with_timezone(&chrono::FixedOffset::east_opt(3 * 3600).unwrap())
}

fn route(kind: &str, page: usize, date: Option<NaiveDate>, key: &str) -> String {
    format!(
        "uw:{kind}:{page}:{}:{key}",
        date.map(|date| date.format("%Y%m%d").to_string())
            .unwrap_or_else(|| "0".into())
    )
}
fn button(
    label: impl Into<String>,
    kind: &str,
    page: usize,
    date: Option<NaiveDate>,
    key: &str,
) -> InlineKeyboardButton {
    InlineKeyboardButton::callback(label, route(kind, page, date, key))
}
fn back(kind: &str) -> Vec<InlineKeyboardButton> {
    let label = match kind {
        "home" | "settingshome" => "← В меню",
        "settings" => "← К настройкам",
        _ => "← К списку",
    };
    vec![button(label, kind, 0, None, "-")]
}
fn key(name: &str) -> String {
    format!("{:x}", md5::compute(schedule::normalize(name)))[..16].to_string()
}
pub fn week_of(date: NaiveDate) -> NaiveDate {
    date - Days::new(date.weekday().num_days_from_monday().into())
}

pub fn main_keyboard() -> InlineKeyboardMarkup {
    InlineKeyboardMarkup::new(vec![
        vec![
            button("Группы", GROUP, 0, None, "-").style("primary"),
            button("Преподаватели", TEACHER, 0, None, "-"),
        ],
        vec![
            button("Кабинеты", ROOM, 0, None, "-").style("success"),
            InlineKeyboardButton::callback("Настройки", "cmd:settings"),
        ],
    ])
}

fn expired_callback(error: &Error) -> bool {
    matches!(error, Error::Api(api::Error::Telegram { code: 400, description, .. })
        if description.contains("query is too old") || description.contains("query ID is invalid"))
}

pub async fn acknowledge(ctx: &Context, text: Option<&str>) {
    if let Err(error) = ctx.answer_callback(text).await {
        if !expired_callback(&error) {
            tracing::debug!("Не удалось подтвердить нажатие");
        }
    }
}

async fn screen(
    ctx: &Context,
    id: Option<i64>,
    text: &str,
    rows: Vec<Vec<InlineKeyboardButton>>,
) -> Result<i64> {
    let keyboard = InlineKeyboardMarkup::new(rows);
    if let Some(id) = id {
        let chat = ctx.chat_id()?;
        let edit = ctx
            .bot
            .execute(
                EditMessageText::new()
                    .chat_id(chat)
                    .message_id(id)
                    .text(text)
                    .parse_mode("HTML")
                    .link_preview_options(nyagram::api::objects::message::LinkPreviewOptions::new().is_disabled(true))
                    .reply_markup(keyboard.clone()),
            )
            .await;
        match edit {
            Ok(_) => return Ok(id),
            Err(api::Error::Telegram {
                code: 400,
                description,
                ..
            }) if description.contains("message is not modified") => return Ok(id),
            Err(api::Error::Telegram {
                code: 400,
                description,
                ..
            }) if description.contains("there is no text")
                || description.contains("message to edit not found")
                || description.contains("message can't be edited") =>
            {
                let sent = crate::messages::reply_keyboard(ctx, text, keyboard).await?;
                let _ = ctx.bot.execute(DeleteMessage::new(chat.into(), id)).await;
                return Ok(sent.message_id);
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(crate::messages::reply_keyboard(ctx, text, keyboard)
        .await?
        .message_id)
}

pub async fn home(ctx: &Context, session: &Session<FlowState>, id: Option<i64>) -> Result<()> {
    if matches!(
        session.state().await?,
        Some(FlowState::MenuGroup | FlowState::MenuTeacher | FlowState::GroupInput)
    ) {
        session.clear().await?;
    }
    screen(
        ctx,
        id,
        &crate::messages::with_footer(WELCOME),
        main_keyboard().inline_keyboard,
    )
    .await?;
    Ok(())
}

fn entries(week: &Week, kind: &str) -> Vec<String> {
    let names: BTreeSet<_> = match kind {
        GROUP => week.lessons.iter().map(|l| l.group.trim()).collect(),
        TEACHER => week
            .lessons
            .iter()
            .flat_map(|l| l.teacher.split('/').map(str::trim))
            .filter(|name| name.chars().any(char::is_alphabetic))
            .collect(),
        _ => week
            .lessons
            .iter()
            .flat_map(|l| cards::rooms(&l.subject))
            .collect(),
    };
    let mut names: Vec<_> = names
        .into_iter()
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();
    names.sort_by_key(|name| {
        (
            name.parse::<u32>().unwrap_or(u32::MAX),
            schedule::normalize(name),
        )
    });
    names.dedup_by(|a, b| schedule::normalize(a) == schedule::normalize(b));
    names
}

fn favorite_list<'a>(prefs: &'a MenuPreferences, kind: &str) -> &'a [Favorite] {
    if kind == GROUP {
        &prefs.groups
    } else {
        &prefs.teachers
    }
}
fn favorite_list_mut<'a>(prefs: &'a mut MenuPreferences, kind: &str) -> &'a mut Vec<Favorite> {
    if kind == GROUP {
        &mut prefs.groups
    } else {
        &mut prefs.teachers
    }
}
fn named_lessons(week: &Week, kind: &str, name: &str) -> Vec<Lesson> {
    match kind {
        GROUP => schedule::for_group(&week.lessons, name),
        TEACHER => week
            .lessons
            .iter()
            .filter(|lesson| {
                lesson
                    .teacher
                    .split('/')
                    .any(|teacher| schedule::normalize(teacher) == schedule::normalize(name))
            })
            .cloned()
            .collect(),
        _ => week
            .lessons
            .iter()
            .filter(|lesson| {
                cards::rooms(&lesson.subject)
                    .any(|room| schedule::normalize(room) == schedule::normalize(name))
            })
            .cloned()
            .collect(),
    }
}

async fn current(db: &Storage) -> anyhow::Result<Option<Week>> {
    let Some(date) = db.archive_dates().await?.first().copied() else {
        return Ok(None);
    };
    db.menu_week(date).await
}
pub async fn live(db: &Storage) -> anyhow::Result<Option<Week>> {
    let lessons = db.lessons().await?;
    if lessons.is_empty() {
        return Ok(None);
    }
    let date = db
        .week_start()
        .await?
        .map(week_of)
        .unwrap_or_else(|| week_of(local_now().date_naive()));
    let bells = db.previous_bells().await?.unwrap_or_default();
    Ok(Some(Week {
        date,
        bells,
        lessons,
    }))
}
async fn get_week(db: &Storage, date: Option<NaiveDate>) -> anyhow::Result<Option<Week>> {
    match date {
        Some(date) => db.menu_week(date).await,
        None => current(db).await,
    }
}

fn list_rows(
    names: &[String],
    kind: &str,
    week: NaiveDate,
    page: usize,
) -> Vec<Vec<InlineKeyboardButton>> {
    let pages = names.len().max(1).div_ceil(PAGE_SIZE);
    let page = page.min(pages - 1);
    let mut rows: Vec<_> = names
        .iter()
        .skip(page * PAGE_SIZE)
        .take(PAGE_SIZE)
        .collect::<Vec<_>>()
        .chunks(2)
        .map(|row| {
            row.iter()
                .map(|name| {
                    button(
                        name.as_str(),
                        &format!("v{kind}"),
                        0,
                        Some(week),
                        &key(name),
                    )
                })
                .collect()
        })
        .collect();
    let mut nav = Vec::new();
    if page > 0 {
        nav.push(button("← Страница", kind, page - 1, Some(week), "-"));
    }
    if page + 1 < pages {
        nav.push(button("Страница →", kind, page + 1, Some(week), "-"));
    }
    if !nav.is_empty() {
        rows.push(nav);
    }
    rows.push(back("home"));
    rows
}

async fn choose(
    ctx: &Context,
    session: &Session<FlowState>,
    id: Option<i64>,
    kind: &str,
    date: Option<NaiveDate>,
    page: usize,
    matches: Option<Vec<String>>,
) -> Result<()> {
    let db = ctx.state::<Storage>()?;
    let Some(week) = get_week(&db, date).await.map_err(err)? else {
        screen(
            ctx,
            id,
            "Расписание пока не загружено. Бот проверяет сайт колледжа автоматически.",
            vec![back("home")],
        )
        .await?;
        return Ok(());
    };
    let prompt = if kind == GROUP {
        "<b>Группы</b>\nНажмите на код группы или пришлите его сообщением. Например, И-255."
    } else {
        "<b>Преподаватели</b>\nНажмите на имя или пришлите фамилию либо инициалы."
    };
    let manual_state = if kind == GROUP {
        FlowState::MenuGroup
    } else {
        FlowState::MenuTeacher
    };
    let matches = if matches.is_none()
        && date.is_some()
        && session.state().await? == Some(manual_state)
        && session.data::<i64>("menu_message").await? == id
        && session
            .data::<String>("menu_week")
            .await?
            .is_some_and(|value| value == week.date.to_string())
    {
        session.data::<Vec<String>>("menu_matches").await?
    } else {
        matches
    };
    let names = matches.clone().unwrap_or_else(|| entries(&week, kind));
    let message = screen(ctx, id, prompt, list_rows(&names, kind, week.date, page)).await?;
    session.start(manual_state).await?;
    if let Some(matches) = matches {
        session.set_data("menu_matches", matches).await?;
    }
    session.set_data("menu_message", message).await?;
    session.set_data("menu_week", week.date.to_string()).await?;
    Ok(())
}

fn teacher_names(week: &Week, query: &str) -> Vec<String> {
    let query = schedule::normalize(query);
    let names = entries(week, TEACHER);
    if let Some(exact) = names.iter().find(|name| schedule::normalize(name) == query) {
        return vec![exact.clone()];
    }
    let query_letters: String = query.chars().filter(|ch| ch.is_alphabetic()).collect();
    names
        .into_iter()
        .filter(|name| {
            let normalized = schedule::normalize(name);
            normalized.contains(&query)
                || ((2..=3).contains(&query_letters.chars().count()) && {
                    let initials: String = normalized
                        .split(|ch: char| !ch.is_alphabetic())
                        .filter_map(|part| part.chars().next())
                        .collect();
                    initials.starts_with(&query_letters) || initials.ends_with(&query_letters)
                })
        })
        .collect()
}

pub async fn find(
    ctx: &Context,
    session: &Session<FlowState>,
    kind: &str,
    query: &str,
    manual: bool,
    quiet: bool,
) -> Result<bool> {
    let db = ctx.state::<Storage>()?;
    let id = if manual {
        session.data::<i64>("menu_message").await?
    } else {
        None
    };
    let date = if manual {
        session
            .data::<String>("menu_week")
            .await?
            .and_then(|s| s.parse().ok())
    } else {
        None
    };
    let Some(week) = get_week(&db, date).await.map_err(err)? else {
        if !quiet {
            ctx.reply("Расписание ещё не загружено.").await?;
        }
        return Ok(false);
    };
    let names = if kind == GROUP {
        schedule::resolve_group(&week.lessons, query)
    } else {
        teacher_names(&week, query)
    };
    match names.as_slice() {
        [name] => {
            show_card(ctx, id, &db, &week, kind, name, 0).await?;
            if manual {
                session.clear().await?;
            }
        }
        [] => {
            if !quiet {
                ctx.reply(if kind == GROUP {
                    "Группа не найдена. Проверьте название."
                } else {
                    "Преподаватель не найден. Проверьте фамилию."
                })
                .await?;
            }
            return Ok(false);
        }
        _ => choose(ctx, session, id, kind, Some(week.date), 0, Some(names)).await?,
    }
    Ok(true)
}

async fn manual_group(ctx: Context, session: Session<FlowState>) -> Result<()> {
    if let Some(query) = ctx.text().map(str::trim).filter(|s| !s.is_empty()) {
        find(&ctx, &session, GROUP, query, true, false).await?;
    }
    Ok(())
}

async fn manual_teacher(ctx: Context, session: Session<FlowState>) -> Result<()> {
    if let Some(query) = ctx.text().map(str::trim).filter(|s| !s.is_empty()) {
        find(&ctx, &session, TEACHER, query, true, false).await?;
    }
    Ok(())
}

pub async fn teacher_text(ctx: &Context, query: &str, quiet: bool) -> Result<bool> {
    find(ctx, &ctx.session()?, TEACHER, query, false, quiet).await
}

pub async fn group_text(ctx: &Context, query: &str) -> Result<bool> {
    find(ctx, &ctx.session()?, GROUP, query, false, true).await
}

fn heading(kind: &str, name: &str) -> String {
    match kind {
        GROUP => format!("Расписание для группы {name}"),
        TEACHER => format!("Расписание для преподавателя {name}"),
        _ => format!("Расписание аудитории {name}"),
    }
}

async fn image(
    week: &Week,
    rows: Vec<Lesson>,
    kind: &str,
    title: String,
    compact: bool,
) -> Result<InputFile> {
    let date = week.date;
    let bells = week.bells.clone();
    let group_mode = kind == GROUP;
    let bytes = tokio::task::spawn_blocking(move || {
        cards::render(&title, date, &bells, &rows, compact, group_mode)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    Ok(InputFile::bytes("schedule.png", bytes)?)
}

async fn show_card(
    ctx: &Context,
    id: Option<i64>,
    db: &Storage,
    week: &Week,
    kind: &str,
    name: &str,
    page: usize,
) -> Result<()> {
    let mut all = named_lessons(week, kind, name);
    let user = ctx.user_id()?;
    let prefs = db.menu_preferences(user).await.map_err(err)?;
    if kind == GROUP {
        let settings = db.settings(user).await.map_err(err)?;
        let codes = settings.is_some_and(|setting| setting.show_codes);
        let aliases = db
            .aliases(user)
            .await
            .map_err(err)?
            .into_iter()
            .map(|(_, old, new)| (schedule::normalize(&old), new))
            .collect();
        for lesson in &mut all {
            lesson.subject = schedule::display_lesson_line(&lesson.subject, &aliases, codes);
        }
    }
    let title = heading(kind, name);
    let key = key(name);
    let dates = db.archive_dates().await.map_err(err)?;
    let position = dates.iter().position(|date| *date == week.date);
    let mut buttons = Vec::new();
    if let Some(position) = position {
        let mut nav = Vec::new();
        if let Some(date) = dates.get(position + 1) {
            nav.push(button(
                format!("← С {}", date.format("%d.%m")),
                &format!("v{kind}"),
                0,
                Some(*date),
                &key,
            ));
        }
        if position > 0 {
            nav.push(
                button(
                    format!("С {} →", dates[position - 1].format("%d.%m")),
                    &format!("v{kind}"),
                    0,
                    Some(dates[position - 1]),
                    &key,
                )
                .style("primary"),
            );
        }
        if !nav.is_empty() {
            buttons.push(nav);
        }
    }
    // Telegram bounds photo dimensions. Keep dense schedules readable in multiple cards.
    all.sort_by(|a, b| (a.day, a.number, &a.group).cmp(&(b.day, b.number, &b.group)));
    let pages = all.len().max(1).div_ceil(45);
    let page = page.min(pages - 1);
    if pages > 1 {
        let mut nav = Vec::new();
        if page > 0 {
            nav.push(button(
                "← Часть",
                &format!("v{kind}"),
                page - 1,
                Some(week.date),
                &key,
            ));
        }
        if page + 1 < pages {
            nav.push(button(
                "Часть →",
                &format!("v{kind}"),
                page + 1,
                Some(week.date),
                &key,
            ));
        }
        buttons.push(nav);
    }
    let mut action = vec![button("Другой вариант", kind, 0, Some(week.date), "-")];
    if kind != ROOM && ctx.is_private_chat() {
        let saved = favorite_list(&prefs, kind)
            .iter()
            .any(|favorite| crate::menu::key(&favorite.name) == key);
        let favorite = button(
            if saved {
                "Убрать из избранного"
            } else {
                "В избранное"
            },
            &format!("f{kind}"),
            page,
            Some(week.date),
            &key,
        );
        action.push(if saved {
            favorite.style("primary")
        } else {
            favorite
        });
    }
    buttons.insert(0, action);
    let caption = format!(
        "<b>{}</b>\n{} — {}{}",
        schedule::escape_html(&title),
        week.date.format("%d.%m"),
        (week.date + Days::new(6)).format("%d.%m.%Y"),
        if pages > 1 {
            format!(" · {}/{}", page + 1, pages)
        } else {
            String::new()
        }
    );
    let caption = crate::messages::with_footer(&caption);
    let rows = all.into_iter().skip(page * 45).take(45).collect();
    let file = image(week, rows, kind, title, prefs.compact).await?;
    let chat = ctx.chat_id()?;
    let markup = InlineKeyboardMarkup::new(buttons);
    if let Some(message) = id {
        let input = InputMediaPhoto::new(file.clone())
            .caption(&caption)
            .parse_mode("HTML");
        let edit = ctx
            .bot
            .execute(
                EditMessageMedia::new(input.into())
                    .chat_id(chat)
                    .message_id(message)
                    .reply_markup(markup.clone()),
            )
            .await;
        match edit {
            Ok(_) => return Ok(()),
            Err(api::Error::Telegram {
                code: 400,
                description,
                ..
            }) if description.contains("message is not modified") => return Ok(()),
            Err(api::Error::Telegram {
                code: 400,
                description,
                ..
            }) if description.contains("message to edit not found")
                || description.contains("message can't be edited")
                || description.contains("there is no media") => {}
            Err(error) => return Err(error.into()),
        }
    }
    ctx.bot
        .execute(
            SendPhoto::new(file)
                .chat_id(chat)
                .caption(caption)
                .parse_mode("HTML")
                .reply_markup(markup),
        )
        .await?;
    if let Some(id) = id {
        let _ = ctx.bot.execute(DeleteMessage::new(chat.into(), id)).await;
    }
    Ok(())
}

async fn rooms(
    ctx: &Context,
    id: Option<i64>,
    db: &Storage,
    command_day: Option<NaiveDate>,
    page: usize,
) -> Result<()> {
    let Some(latest) = current(db).await.map_err(err)? else {
        screen(
            ctx,
            id,
            "Расписание аудиторий пока не загружено.",
            vec![back("home")],
        )
        .await?;
        return Ok(());
    };
    let now = local_now();
    let today = now.date_naive();
    let day = command_day.unwrap_or_else(|| {
        if week_of(today) == latest.date {
            latest.date + Days::new(today.weekday().num_days_from_monday().min(5).into())
        } else {
            latest.date
        }
    });
    let start = week_of(day);
    let Some(week) = get_week(db, Some(start)).await.map_err(err)? else {
        screen(ctx, id, "Этой недели ещё нет в архиве.", vec![back(ROOM)]).await?;
        return Ok(());
    };
    let names = entries(&week, ROOM);
    let weekday = day.weekday().number_from_monday() as u8;
    let mut booked = BTreeSet::new();
    let mut occupied = BTreeSet::new();
    let now_minute = now.hour() * 60 + now.minute();
    let mut last_end = None;
    for lesson in week.lessons.iter().filter(|l| l.day == weekday) {
        booked.extend(cards::rooms(&lesson.subject));
        if let Some((begin, end)) = cards::bell(&week.bells, lesson.day, lesson.number) {
            last_end = last_end.max(Some(end));
            if begin <= now_minute && now_minute < end {
                occupied.extend(cards::rooms(&lesson.subject));
            }
        }
    }
    let empty: Vec<_> = names
        .iter()
        .filter(|room| !booked.contains(room.as_str()))
        .take(20)
        .cloned()
        .collect();
    let mut text = format!("<b>Кабинеты</b>\n{} · по расписанию занято {} из {}.\nВыберите день или откройте неделю кабинета.\n",
        cards::date_label(day), booked.len(), names.len());
    if today == day {
        if last_end.is_some_and(|end| now_minute >= end) {
            text.push_str("\nНа сегодня занятия закончились.");
        } else if last_end.is_some() {
            let _ = write!(
                text,
                "\nСейчас свободно {} из {}.",
                names.len().saturating_sub(occupied.len()),
                names.len()
            );
        }
    }
    if !empty.is_empty() {
        let _ = write!(
            text,
            "\nВесь день свободны <b>{}</b>",
            schedule::escape_html(&empty.join(", "))
        );
    }
    let pages = names.len().max(1).div_ceil(ROOM_PAGE);
    let page = page.min(pages - 1);
    let mut buttons = Vec::new();
    let weekdays = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
    for (base, names) in weekdays.chunks(3).enumerate() {
        buttons.push(
            names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let d = start + Days::new((base * 3 + i) as u64);
                    let label = format!("{name} {}", d.day());
                    let day_button = button(label, ROOM, 0, Some(d), "-");
                    if d == day {
                        day_button.style("primary")
                    } else {
                        day_button
                    }
                })
                .collect(),
        );
    }
    let mut room_buttons: Vec<_> = names
        .iter()
        .skip(page * ROOM_PAGE)
        .take(ROOM_PAGE)
        .collect::<Vec<_>>()
        .chunks(3)
        .map(|row| {
            row.iter()
                .map(|name| button(name.as_str(), "vr", 0, Some(start), &key(name)))
                .collect()
        })
        .collect();
    if pages > 1 {
        let mut nav = Vec::new();
        if page > 0 {
            nav.push(button("◀️", ROOM, page - 1, Some(day), "-"));
        }
        nav.push(button(
            format!("Стр. {}/{}", page + 1, pages),
            ROOM,
            page,
            Some(day),
            "-",
        ));
        if page + 1 < pages {
            nav.push(button("▶️", ROOM, page + 1, Some(day), "-"));
        }
        room_buttons.push(nav);
    }
    buttons.extend(room_buttons);
    let dates = db.archive_dates().await.map_err(err)?;
    if let Some(index) = dates.iter().position(|date| *date == start) {
        let mut nav = Vec::new();
        if let Some(date) = dates.get(index + 1) {
            nav.push(button(
                format!("← Неделя с {}", date.format("%d.%m")),
                ROOM,
                0,
                Some(*date),
                "-",
            ));
        }
        if index > 0 {
            nav.push(button(
                format!("Неделя с {} →", dates[index - 1].format("%d.%m")),
                ROOM,
                0,
                Some(dates[index - 1]),
                "-",
            ));
        }
        if !nav.is_empty() {
            buttons.push(nav);
        }
    }
    buttons.push(back("home"));
    screen(ctx, id, &text, buttons).await?;
    Ok(())
}

pub async fn settings(ctx: &Context, id: Option<i64>) -> Result<()> {
    if !ctx.is_private_chat() {
        screen(
            ctx,
            id,
            "Настройки доступны в личном чате с ботом.",
            vec![back("home")],
        )
        .await?;
        return Ok(());
    }
    let session = ctx.session::<FlowState>()?;
    if matches!(
        session.state().await?,
        Some(FlowState::MenuGroup | FlowState::MenuTeacher)
    ) {
        session.clear().await?;
    }
    let db = ctx.state::<Storage>()?;
    let user = ctx.user_id()?;
    db.register(user, ctx.chat_id()?).await.map_err(err)?;
    let prefs = db.menu_preferences(user).await.map_err(err)?;
    let student = db.settings(user).await.map_err(err)?;
    let notices = student.as_ref().is_none_or(|s| s.notifications);
    let codes = student.as_ref().is_some_and(|s| s.show_codes);
    let status = |enabled| if enabled { "вкл." } else { "выкл." };
    let text = "<b>Настройки</b>\n\nСохраните нужные группы и преподавателей, чтобы получать обновления и напоминания. Формат карточки можно изменить здесь.";
    let buttons = vec![
        vec![
            button(
                format!("Группы {}/{LIMIT}", prefs.groups.len()),
                "lg",
                0,
                None,
                "-",
            ),
            button(
                format!("Преподаватели {}/{LIMIT}", prefs.teachers.len()),
                "lt",
                0,
                None,
                "-",
            ),
        ],
        vec![
            button(
                format!("Обновления · {}", status(notices)),
                "notices",
                0,
                None,
                "-",
            ),
            button(
                format!("Напоминания · {}", prefs.reminder_minutes.len()),
                "reminders",
                0,
                None,
                "-",
            ),
        ],
        vec![
            button(
                if prefs.compact {
                    "Фото · компактно"
                } else {
                    "Фото · подробно"
                },
                "compact",
                0,
                None,
                "-",
            )
            .style("primary"),
            button("Экспорт .ics", "calendar", 0, None, "-"),
        ],
        vec![
            InlineKeyboardButton::callback("Моя группа", "settings:change_group"),
            InlineKeyboardButton::callback("Алиасы", "settings:aliases"),
            InlineKeyboardButton::callback(
                format!("Коды · {}", status(codes)),
                "settings:toggle_codes",
            ),
        ],
        back("settingshome"),
    ];
    screen(ctx, id, text, buttons).await?;
    Ok(())
}

async fn favorites(ctx: &Context, id: Option<i64>, db: &Storage, kind: &str) -> Result<()> {
    let prefs = db.menu_preferences(ctx.user_id()?).await.map_err(err)?;
    let list = favorite_list(&prefs, kind);
    let mut buttons = Vec::new();
    for item in list {
        let hash = key(&item.name);
        buttons.push(vec![
            button(&item.name, &format!("v{kind}"), 0, None, &hash),
            button(
                if item.muted { "🔔" } else { "🔕" },
                &format!("m{kind}"),
                0,
                None,
                &hash,
            ),
            button("🗑", &format!("d{kind}"), 0, None, &hash).style("danger"),
        ]);
    }
    buttons.push(vec![
        button("Добавить в список", kind, 0, None, "-").style("primary")
    ]);
    buttons.push(back("settings"));
    screen(
        ctx,
        id,
        if kind == GROUP {
            "<b>Мои группы</b>"
        } else {
            "<b>Мои преподаватели</b>"
        },
        buttons,
    )
    .await?;
    Ok(())
}

async fn reminders(ctx: &Context, id: Option<i64>, db: &Storage) -> Result<()> {
    let prefs = db.menu_preferences(ctx.user_id()?).await.map_err(err)?;
    let mut buttons: Vec<_> = [15, 30, 60, 120]
        .chunks(2)
        .map(|row| {
            row.iter()
                .map(|&minutes| {
                    let selected = prefs.reminder_minutes.contains(&(minutes as u32));
                    let label = if selected {
                        format!("✓ {minutes} мин.")
                    } else {
                        format!("{minutes} мин.")
                    };
                    let option = button(label, "reminders", minutes, None, "-");
                    if selected {
                        option.style("primary")
                    } else {
                        option
                    }
                })
                .collect()
        })
        .collect();
    buttons.push(back("settings"));
    screen(ctx, id, "<b>Напоминания</b>\nЗа сколько минут до первой пары прислать карточку? Можно выбрать несколько вариантов.", buttons).await?;
    Ok(())
}

fn ical_text(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace(['\r', '\n'], " ")
        .replace(';', "\\;")
        .replace(',', "\\,")
}
fn fold_calendar(input: &str) -> String {
    let mut output = String::new();
    for line in input.lines() {
        let mut width = 0;
        for ch in line.chars() {
            if width + ch.len_utf8() > 75 {
                output.push_str("\r\n ");
                width = 1;
            }
            output.push(ch);
            width += ch.len_utf8();
        }
        output.push_str("\r\n");
    }
    output
}
async fn calendar(ctx: &Context, db: &Storage) -> Result<()> {
    let Some(week) = current(db).await.map_err(err)? else {
        ctx.reply("Расписание ещё не загружено.").await?;
        return Ok(());
    };
    let prefs = db.menu_preferences(ctx.user_id()?).await.map_err(err)?;
    let mut groups: Vec<_> = prefs.groups.into_iter().map(|x| x.name).collect();
    if let Some(group) = db.group_for(ctx.user_id()?).await.map_err(err)? {
        groups.push(group);
    }
    let teachers: Vec<_> = prefs.teachers.into_iter().map(|x| x.name).collect();
    let mut events = String::from(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//Uwubot//Schedule//RU\nCALSCALE:GREGORIAN\n",
    );
    let stamp = Utc::now().format("%Y%m%dT%H%M%SZ");
    let mut seen = BTreeSet::new();
    for lesson in &week.lessons {
        if !groups
            .iter()
            .any(|group| schedule::normalize(group) == schedule::normalize(&lesson.group))
            && !teachers
                .iter()
                .any(|teacher| schedule::teacher_matches(&lesson.teacher, teacher))
        {
            continue;
        }
        let Some((start, end)) = cards::bell(&week.bells, lesson.day, lesson.number) else {
            continue;
        };
        let date = week.date + Days::new(u64::from(lesson.day.saturating_sub(1)));
        let uid = format!("{:x}", md5::compute(format!("{date}:{lesson:?}")));
        if !seen.insert(uid.clone()) {
            continue;
        }
        let offset = chrono::FixedOffset::east_opt(3 * 3600).unwrap();
        let time = |minutes: u32| {
            date.and_hms_opt(minutes / 60, minutes % 60, 0)
                .unwrap()
                .and_local_timezone(offset)
                .unwrap()
                .with_timezone(&Utc)
                .format("%Y%m%dT%H%M%SZ")
        };
        let _ = writeln!(events, "BEGIN:VEVENT\nUID:{uid}@uwubot\nDTSTAMP:{stamp}\nDTSTART:{}\nDTEND:{}\nSUMMARY:{}\nLOCATION:{}\nEND:VEVENT",
            time(start), time(end), ical_text(&format!("{} · {}", lesson.group, cards::subject(&lesson.subject))),
            ical_text(&cards::rooms(&lesson.subject).collect::<Vec<_>>().join(" / ")));
    }
    if seen.is_empty() {
        ctx.reply("Выберите группу или добавьте группу либо преподавателя в избранное.")
            .await?;
        return Ok(());
    }
    events.push_str("END:VCALENDAR\n");
    let file = InputFile::bytes("raspisanie.ics", fold_calendar(&events).into_bytes())?;
    ctx.bot
        .execute(SendDocument::new(file).chat_id(ctx.chat_id()?))
        .await?;
    Ok(())
}

async fn navigate(
    ctx: Context,
    session: Session<FlowState>,
    kind: String,
    page: usize,
    date: String,
    hash: String,
) -> Result<()> {
    let date = NaiveDate::parse_from_str(&date, "%Y%m%d").ok();
    let id = ctx.message().map(|message| message.message_id);
    let db = ctx.state::<Storage>()?;
    let user = ctx.user_id()?;
    let chat = ctx.chat_id()?;
    acknowledge(&ctx, None).await;
    if !ctx.is_private_chat()
        && matches!(
            kind.as_str(),
            "notices"
                | "compact"
                | "reminders"
                | "calendar"
                | "lg"
                | "lt"
                | "mg"
                | "mt"
                | "dg"
                | "dt"
                | "fg"
                | "ft"
        )
    {
        return screen(
            &ctx,
            id,
            "Эта настройка доступна в личном чате с ботом.",
            vec![back("home")],
        )
        .await
        .map(|_| ());
    }
    match kind.as_str() {
        "home" | "settingshome" => home(&ctx, &session, id).await?,
        GROUP | TEACHER => choose(&ctx, &session, id, &kind, date, page, None).await?,
        ROOM => {
            if matches!(
                session.state().await?,
                Some(FlowState::MenuGroup | FlowState::MenuTeacher)
            ) {
                session.clear().await?;
            }
            rooms(&ctx, id, &db, date, page).await?;
        }
        "settings" => settings(&ctx, id).await?,
        "notices" => {
            db.register(user, chat).await.map_err(err)?;
            db.toggle(user, "notifications").await.map_err(err)?;
            settings(&ctx, id).await?;
        }
        "compact" => {
            db.edit_menu_preferences(user, chat, |prefs| prefs.compact = !prefs.compact)
                .await
                .map_err(err)?;
            settings(&ctx, id).await?;
        }
        "reminders" => {
            if [15, 30, 60, 120].contains(&page) {
                db.edit_menu_preferences(user, chat, |prefs| {
                    let minutes = page as u32;
                    if prefs.reminder_minutes.contains(&minutes) {
                        prefs.reminder_minutes.retain(|m| *m != minutes);
                    } else {
                        prefs.reminder_minutes.push(minutes);
                        prefs.reminder_minutes.sort_unstable();
                    }
                })
                .await
                .map_err(err)?;
            }
            reminders(&ctx, id, &db).await?;
        }
        "calendar" => calendar(&ctx, &db).await?,
        "lg" | "lt" | "mg" | "mt" | "dg" | "dt" => {
            let item_kind = &kind[1..];
            if !kind.starts_with('l') {
                db.edit_menu_preferences(user, chat, |prefs| {
                    let list = favorite_list_mut(prefs, item_kind);
                    if kind.starts_with('d') {
                        list.retain(|item| key(&item.name) != hash);
                    } else if let Some(item) = list.iter_mut().find(|item| key(&item.name) == hash)
                    {
                        item.muted = !item.muted;
                    }
                })
                .await
                .map_err(err)?;
            }
            favorites(&ctx, id, &db, item_kind).await?;
        }
        "vg" | "vt" | "vr" | "fg" | "ft" => {
            let item_kind = &kind[1..];
            let Some(week) = get_week(&db, date).await.map_err(err)? else {
                screen(
                    &ctx,
                    id,
                    "Этой недели пока нет в архиве.",
                    vec![back(item_kind)],
                )
                .await?;
                return Ok(());
            };
            let mut name = entries(&week, item_kind)
                .into_iter()
                .find(|name| key(name) == hash);
            // A name can be absent in the requested week, but still known in another week.
            if name.is_none() {
                let prefs = db.menu_preferences(user).await.map_err(err)?;
                name = favorite_list(&prefs, item_kind)
                    .iter()
                    .find(|item| key(&item.name) == hash)
                    .map(|item| item.name.clone());
                if name.is_none() {
                    for other in db
                        .archive_dates()
                        .await
                        .map_err(err)?
                        .into_iter()
                        .filter(|other| *other != week.date)
                    {
                        if let Some(week) = db.menu_week(other).await.map_err(err)? {
                            name = entries(&week, item_kind)
                                .into_iter()
                                .find(|name| key(name) == hash);
                            if name.is_some() {
                                break;
                            }
                        }
                    }
                }
            }
            let Some(name) = name else {
                screen(
                    &ctx,
                    id,
                    "Выбор устарел. Откройте список снова.",
                    vec![back(item_kind)],
                )
                .await?;
                return Ok(());
            };
            if kind.starts_with('f') {
                let added = db
                    .edit_menu_preferences(user, chat, |prefs| {
                        let list = favorite_list_mut(prefs, item_kind);
                        if let Some(index) = list.iter().position(|item| key(&item.name) == hash) {
                            list.remove(index);
                            true
                        } else if list.len() < LIMIT {
                            list.push(Favorite {
                                name: name.clone(),
                                muted: false,
                            });
                            true
                        } else {
                            false
                        }
                    })
                    .await
                    .map_err(err)?;
                if !added {
                    ctx.reply(format!(
                        "В этом разделе можно запомнить до {LIMIT} позиций."
                    ))
                    .await?;
                }
            }
            if matches!(
                session.state().await?,
                Some(FlowState::MenuGroup | FlowState::MenuTeacher)
            ) {
                session.clear().await?;
            }
            show_card(&ctx, id, &db, &week, item_kind, &name, page).await?;
        }
        _ => {}
    }
    Ok(())
}

pub fn archived_week(date: NaiveDate, bundle: crate::parser::Bundle) -> Option<Week> {
    if bundle.lessons.is_empty()
        || bundle
            .week_start
            .is_some_and(|parsed| week_of(parsed) != date)
    {
        return None;
    }
    Some(Week {
        date,
        bells: bundle.bells,
        lessons: bundle.lessons,
    })
}

async fn send_schedule_photo(
    bot: &Bot,
    chat: i64,
    week: &Week,
    rows: Vec<Lesson>,
    kind: &str,
    name: &str,
    compact: bool,
    label: &str,
) -> Result<()> {
    let title = heading(kind, name);
    for part in rows.chunks(45) {
        let file = image(week, part.to_vec(), kind, title.clone(), compact).await?;
        let caption = crate::messages::with_footer(&format!(
            "{label}\n<b>{}</b>",
            schedule::escape_html(&title)
        ));
        let markup = InlineKeyboardMarkup::new(vec![vec![button(
            "📅 Открыть расписание",
            &format!("v{kind}"),
            0,
            Some(week.date),
            &key(name),
        )]]);
        bot.execute(
            SendPhoto::new(file)
                .chat_id(chat)
                .caption(caption)
                .parse_mode("HTML")
                .reply_markup(markup),
        )
        .await?;
    }
    Ok(())
}

pub async fn announce_week(db: &Storage, bot: &Bot, week: &Week) -> anyhow::Result<usize> {
    let mut delivered = 0;
    for (user, chat, group) in db.notification_targets().await? {
        let prefs = db.menu_preferences(user).await?;
        let mut groups = prefs.groups.clone();
        if let Some(group) = group {
            if !groups
                .iter()
                .any(|item| schedule::normalize(&item.name) == schedule::normalize(&group))
            {
                groups.push(Favorite {
                    name: group,
                    muted: false,
                });
            }
        }
        for (kind, items) in [(GROUP, &groups), (TEACHER, &prefs.teachers)] {
            for favorite in items.iter().filter(|item| !item.muted) {
                let rows = named_lessons(week, kind, &favorite.name);
                if rows.is_empty() {
                    continue;
                }
                match send_schedule_photo(
                    bot,
                    chat,
                    week,
                    rows,
                    kind,
                    &favorite.name,
                    prefs.compact,
                    "🗓 Новое расписание",
                )
                .await
                {
                    Ok(_) => delivered += 1,
                    Err(_) => tracing::warn!("Не удалось отправить фото нового расписания"),
                }
                tokio::time::sleep(std::time::Duration::from_millis(45)).await;
            }
        }
    }
    Ok(delivered)
}

pub async fn send_reminders(db: &Storage, bot: &Bot) -> anyhow::Result<()> {
    let now = local_now();
    let date = now.date_naive();
    let Some(week) = db.menu_week(week_of(date)).await? else {
        return Ok(());
    };
    let weekday = date.weekday().number_from_monday() as u8;
    let minute = now.hour() * 60 + now.minute();
    for (user, chat, prefs) in db.menu_subscribers().await? {
        if prefs.reminder_minutes.is_empty() {
            continue;
        }
        for (kind, items) in [(GROUP, &prefs.groups), (TEACHER, &prefs.teachers)] {
            for favorite in items.iter().filter(|item| !item.muted) {
                let rows: Vec<_> = named_lessons(&week, kind, &favorite.name)
                    .into_iter()
                    .filter(|l| l.day == weekday)
                    .collect();
                let Some(first) = rows
                    .iter()
                    .filter_map(|lesson| {
                        cards::bell(&week.bells, lesson.day, lesson.number).map(|bell| bell.0)
                    })
                    .min()
                else {
                    continue;
                };
                for lead in &prefs.reminder_minutes {
                    let Some(when) = first.checked_sub(*lead) else {
                        continue;
                    };
                    if !(when..when.saturating_add(2)).contains(&minute) {
                        continue;
                    }
                    let reminder_key = format!(
                        "{:x}",
                        md5::compute(format!("{kind}:{}:{lead}", key(&favorite.name)))
                    );
                    if !db.claim_reminder(user, date, &reminder_key).await? {
                        continue;
                    }
                    let caption = format!("🔔 До первой пары {lead} мин.");
                    if send_schedule_photo(
                        bot,
                        chat,
                        &week,
                        rows.clone(),
                        kind,
                        &favorite.name,
                        prefs.compact,
                        &caption,
                    )
                    .await
                    .is_err()
                    {
                        db.release_reminder(user, date, &reminder_key).await?;
                        tracing::warn!("Не удалось отправить напоминание");
                    }
                }
            }
        }
    }
    Ok(())
}


pub struct MenuController;

#[bot_controller]
impl MenuController {
    #[state(FlowState::MenuGroup)]
    async fn group_input(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        manual_group(ctx, session).await
    }

    #[state(FlowState::MenuTeacher)]
    async fn teacher_input(&self, ctx: Context, session: Session<FlowState>) -> Result<()> {
        manual_teacher(ctx, session).await
    }

    #[callback("uw:{kind}:{page}:{date}:{hash}")]
    async fn navigate(
        &self, ctx: Context, session: Session<FlowState>,
        #[var] kind: String, #[var] page: usize, #[var] date: String, #[var] hash: String,
    ) -> Result<()> {
        navigate(ctx, session, kind, page, date, hash).await
    }
}
