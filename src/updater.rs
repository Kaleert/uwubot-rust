use crate::{
    menu,
    messages::{chunks_with_footer, html_message},
    parser, schedule,
    storage::{self, Storage},
};
use nyagram::prelude::Bot;
use std::{sync::Arc, time::Duration};

#[derive(Clone, Default)]
pub struct RefreshLock {
    pub mutex: Arc<tokio::sync::Mutex<()>>,
}
use anyhow::{bail, Context as _, Result as AnyResult};
use regex::Regex;
use scraper::{Html, Selector};

fn schedule_files(page: &str, base: &str) -> AnyResult<Vec<(String, String)>> {
    let doc = Html::parse_document(page);
    let selector = Selector::parse("a[href]").expect("valid CSS selector");
    let date_re = Regex::new(r"(\d{2})[._](\d{2})[._](\d{4})")?;
    let base = url::Url::parse(base)?;
    let mut candidates = Vec::new();
    for link in doc.select(&selector) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Ok(url) = base.join(href) else {
            continue;
        };
        let path = url.path().to_ascii_lowercase();
        if !path.ends_with(".xls") && !path.ends_with(".xlsx") {
            continue;
        }
        let content = format!("{} {}", link.text().collect::<String>(), href);
        if !content.to_lowercase().contains("расписание") {
            continue;
        }
        let date = date_re
            .captures(&content)
            .map(|captures| format!("{}-{}-{}", &captures[3], &captures[2], &captures[1]))
            .unwrap_or_default();
        if url.origin() == base.origin() {
            candidates.push((date, url.to_string()));
        }
    }
    candidates.sort();
    Ok(candidates)
}

pub async fn download(client: &reqwest::Client, source: &str) -> AnyResult<Vec<u8>> {
    let mut response = client
        .get(source)
        .send()
        .await
        .map_err(reqwest::Error::without_url)?
        .error_for_status()
        .map_err(reqwest::Error::without_url)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        if bytes.len() + chunk.len() > 30_000_000 {
            bail!("Файл слишком большой (макс. 30 МБ)");
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn backfill(db: &Storage, page_url: &str) -> AnyResult<()> {
    let Some(current) = db.archive_dates().await?.into_iter().next() else {
        return Ok(());
    };
    let known: std::collections::BTreeSet<_> = db.archive_dates().await?.into_iter().collect();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let page = client.get(page_url).send().await?.error_for_status()?;
    let base = page.url().clone();
    let files = schedule_files(&page.text().await?, base.as_str())?;
    for (date, source) in files
        .into_iter()
        .rev()
        .filter_map(|(date, source)| {
            let date = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok()?;
            let date = menu::week_of(date);
            (date < current && !known.contains(&date)).then_some((date, source))
        })
        .take(6)
    {
        let result = async {
            let bytes = download(&client, &source).await?;
            let bundle = parser::parse_workbook(&bytes)?;
            if let Some(week) = menu::archived_week(date, bundle) {
                db.remember_week(&week, false).await?;
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        if let Err(error) = result {
            tracing::warn!(%date, "Не удалось загрузить неделю архива: {error:#}");
        }
    }
    Ok(())
}

pub fn change_message(
    group: &str,
    before: &[schedule::Lesson],
    after: &[schedule::Lesson],
) -> Option<String> {
    schedule::diff(before, after).map(|change| {
        format!(
            "🔔 <b>{} · изменения</b>\n\n{}",
            schedule::escape_html(group),
            change
        )
    })
}

pub async fn refresh(
    db: &Storage,
    page_url: &str,
    bot: Option<&Bot>,
    force: bool,
) -> AnyResult<String> {
    db.record_schedule_check().await?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?;
    let page = client.get(page_url).send().await?.error_for_status()?;
    let base = page.url().clone();
    let (_, source) = schedule_files(&page.text().await?, base.as_str())?
        .pop()
        .context("Не нашёл ссылку на расписание Excel")?;
    let bytes = download(&client, &source).await?;
    let file_hash = format!("{:x}", md5::compute(&bytes));
    // Reparse an already downloaded file when the stored schedule format changes.
    let hash = format!("v2:{file_hash}");
    let previous_hash = db.last_hash().await?;
    if !force && previous_hash.as_deref() == Some(hash.as_str()) {
        return Ok("Файл не изменился".into());
    }
    let bundle = parser::parse_workbook(&bytes)?;
    let count = bundle.lessons.len();
    if count == 0 {
        bail!("В файле не найдено занятий");
    }
    let Some(bot) = bot.filter(|_| previous_hash.as_deref() != Some(file_hash.as_str())) else {
        db.update(
            &bundle.lessons,
            &hash,
            &source,
            &bundle.bells,
            &bundle.date_range,
            bundle.week_start,
        )
        .await?;
        return Ok(format!("Загружено занятий: {count}"));
    };
    let old = db.lessons().await?;
    let old_week = db.week_start().await?;
    let old_bells = db.previous_bells().await?;
    let new_week = bundle.week_start.map(menu::week_of);
    let old_start = old_week.map(menu::week_of);
    let is_new_week = new_week.zip(old_start).is_some_and(|(new, old)| new > old);
    if let Some(date) = old_start {
        if !old.is_empty() {
            db.remember_week(
                &storage::Week {
                    date,
                    bells: old_bells.clone().unwrap_or_default(),
                    lessons: old.clone(),
                },
                false,
            )
            .await?;
        }
    }
    let mut groups = std::collections::BTreeSet::new();
    for l in &old {
        groups.insert(l.group.clone());
    }
    for l in &bundle.lessons {
        groups.insert(l.group.clone());
    }
    let mut messages = Vec::new();
    for group in groups {
        let current = schedule::for_group(&bundle.lessons, &group);
        if is_new_week {
            continue;
        }
        let previous = schedule::for_group(&old, &group);
        if let Some(body) = change_message(&group, &previous, &current) {
            messages.push((group, body));
        }
    }
    db.update(
        &bundle.lessons,
        &hash,
        &source,
        &bundle.bells,
        &bundle.date_range,
        bundle.week_start,
    )
    .await?;
    let mut delivered = 0usize;
    if let Some(date) = new_week {
        let week = storage::Week {
            date,
            bells: bundle.bells.clone(),
            lessons: bundle.lessons,
        };
        if is_new_week {
            delivered += menu::announce_week(db, bot, &week).await?;
        }
    }
    // After commit: failures to deliver Telegram notifications do not roll back the schedule.
    for (group, text) in &messages {
        let parts = chunks_with_footer(text);
        for chat in db.subscribed_chats(group).await? {
            for part in &parts {
                if bot.execute(html_message(chat, part)).await.is_ok() {
                    delivered += 1;
                }
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    }
    if let Some(previous) = old_bells {
        if !previous.is_empty() && previous != bundle.bells && !bundle.bells.is_empty() {
            let msg = format!(
                "🔔 <b>Изменилось расписание звонков!</b>\n\n{}",
                schedule::escape_html(&bundle.bells)
            );
            let parts = chunks_with_footer(&msg);
            for chat in db.all_notification_chats().await? {
                for part in &parts {
                    let _ = bot.execute(html_message(chat, part)).await;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        }
    }
    Ok(format!(
        "Обновлено {count} уроков; групп с изменениями: {}; уведомлений отправлено: {delivered}",
        messages.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_listing_accepts_xls_and_xlsx_links() {
        let links = schedule_files(
            r#"<a href="/30_11_2026.XLS?download=1">Расписание</a>
                <a href="23_11_2026.xlsx">Расписание</a>
                <a href="/05_12_2026.xls.pdf">Расписание</a>
                <a href="https://other.test/07_12_2026.xls">Расписание</a>"#,
            "https://school.test/files/",
        )
        .unwrap();

        assert_eq!(links.len(), 2);
        assert_eq!(links[1].0, "2026-11-30");
        assert_eq!(links[1].1, "https://school.test/30_11_2026.XLS?download=1");
    }
}
