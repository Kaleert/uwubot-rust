use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}};

pub const EMPTY_SUBGROUP: &str = "---";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Lesson {
    pub group: String,
    pub day: u8, // ISO weekday: Monday = 1
    pub number: i32,
    pub subject: String,
    pub teacher: String,
}

pub fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn normalize(s: &str) -> String {
    s.trim().to_lowercase().replace('ё', "е").split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn teacher_matches(teacher: &str, query: &str) -> bool {
    let q = normalize(query);
    !q.is_empty() && teacher.split('/').any(|part| normalize(part).contains(&q))
}

pub fn for_teacher(lessons: &[Lesson], query: &str) -> Vec<Lesson> {
    lessons.iter().filter(|l| teacher_matches(&l.teacher, query)).cloned().collect()
}

pub fn for_group(lessons: &[Lesson], group: &str) -> Vec<Lesson> {
    let group = normalize(group).replace([' ', '-'], "");
    lessons.iter().filter(|l| normalize(&l.group).replace([' ', '-'], "") == group).cloned().collect()
}

pub fn day_name(day: u8) -> &'static str {
    match day { 1 => "ПОНЕДЕЛЬНИК", 2 => "ВТОРНИК", 3 => "СРЕДА", 4 => "ЧЕТВЕРГ", 5 => "ПЯТНИЦА", 6 => "СУББОТА", _ => "ВОСКРЕСЕНЬЕ" }
}

// Keep EVERY unique row for a (day, lesson number), including parallel groups and split lessons.
pub fn slot_map(lessons: &[Lesson]) -> BTreeMap<(u8, i32), Vec<Lesson>> {
    let mut result: BTreeMap<(u8, i32), Vec<Lesson>> = BTreeMap::new();
    for lesson in lessons {
        let slot = result.entry((lesson.day, lesson.number)).or_default();
        if !slot.contains(lesson) { slot.push(lesson.clone()); }
    }
    for rows in result.values_mut() {
        rows.sort_by(|a, b| (&a.group, &a.subject, &a.teacher).cmp(&(&b.group, &b.subject, &b.teacher)));
    }
    result
}

pub fn format_schedule(lessons: &[Lesson], title: &str, teacher_mode: bool) -> String {
    let slots = slot_map(lessons);
    if slots.is_empty() { return "⚠️ Ничего не найдено".into(); }
    let mut out = format!("📅 <b>{}</b>\n\n", escape_html(title));
    let days: BTreeSet<_> = slots.keys().map(|(d, _)| *d).collect();
    for day in days {
        out.push_str(&format!("<b>{}</b>\n", day_name(day)));
        let max = slots.keys().filter(|(d, _)| *d == day).map(|(_, n)| *n).max().unwrap_or(5).max(5);
        for number in 1..=max {
            if let Some(rows) = slots.get(&(day, number)) {
                let entries: Vec<String> = rows.iter().map(|l| {
                    if teacher_mode {
                        format!("<b>{}</b>: {}", escape_html(&l.group), escape_html(&subgroup_placeholders(&l.subject)))
                    } else {
                        escape_html(&subgroup_placeholders(&l.subject))
                    }
                }).collect();
                out.push_str(&format!("{} | {}\n", number, entries.join(" / ")));
            } else if !teacher_mode { out.push_str(&format!("{} | —\n", number)); }
        }
        out.push('\n');
    }
    out
}

pub fn diff(old: &[Lesson], new: &[Lesson]) -> Option<String> {
    let before = slot_map(old);
    let after = slot_map(new);
    if before == after { return None; }
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).copied().collect();
    let mut out = String::new();
    let mut previous_day = None;
    for (day, number) in keys {
        let old = before.get(&(day, number)).map_or(&[][..], Vec::as_slice);
        let new = after.get(&(day, number)).map_or(&[][..], Vec::as_slice);
        if old == new { continue; }
        let removed: Vec<_> = old.iter().filter(|lesson| !new.contains(lesson)).collect();
        let added: Vec<_> = new.iter().filter(|lesson| !old.contains(lesson)).collect();
        let show = |rows: &[&Lesson]| rows.iter().map(|lesson| {
            if lesson.teacher.trim().is_empty() { escape_html(&subgroup_placeholders(&lesson.subject)) }
            else { format!("{} · {}", escape_html(&subgroup_placeholders(&lesson.subject)), escape_html(&lesson.teacher)) }
        }).collect::<Vec<_>>().join(" / ");
        let changes = match (removed.as_slice(), added.as_slice()) {
            ([], _) => format!("<i>+ {}</i>", show(&added)),
            (_, []) => format!("<i>Отмена:</i> <s>{}</s>", show(&removed)),
            ([old], [new]) if old.subject == new.subject => {
                let teacher = |name: &str| if name.trim().is_empty() { "—".into() } else { escape_html(name) };
                format!("{} · {} → <i>{}</i>", escape_html(&subgroup_placeholders(&new.subject)), teacher(&old.teacher), teacher(&new.teacher))
            }
            ([old], [new]) if old.teacher == new.teacher => {
                format!("{} → <i>{}</i>", escape_html(&subgroup_placeholders(&old.subject)), escape_html(&subgroup_placeholders(&new.subject)))
            }
            _ => format!("{} → <i>{}</i>", show(&removed), show(&added)),
        };
        if previous_day != Some(day) {
            if previous_day.is_some() { out.push('\n'); }
            out.push_str(&format!("<b>{}</b>\n", day_name(day)));
            previous_day = Some(day);
        }
        out.push_str(&format!("{number} | {changes}\n"));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn l(group: &str, teacher: &str, subject: &str) -> Lesson {
        Lesson { group: group.into(), day: 1, number: 2, subject: subject.into(), teacher: teacher.into() }
    }
    #[test]
    fn duplicate_slot_keeps_both_rows() {
        let rows = vec![l("И-255", "Зиатдинова Л.И.", "ОД.01 Русс. язык"), l("И-255", "Зиатдинова Л.И.", "Зиатдинова Л.И.")];
        assert_eq!(slot_map(&rows)[&(1, 2)].len(), 2);
        assert!(diff(&[], &rows).unwrap().contains("Зиатдинова"));
    }
    #[test]
    fn teacher_search_is_case_insensitive_and_preserves_groups() {
        let rows = vec![l("И-255", "Зиатдинова Л.И.", "Русский"), l("П-111", "Иванова / Зиатдинова Л.И.", "Литература")];
        assert_eq!(for_teacher(&rows, "зиатдинова").len(), 2);
        let formatted = format_schedule(&rows, "Зиатдинова", true);
        assert!(formatted.contains("И-255") && formatted.contains("П-111"));
    }
    #[test]
    fn teacher_replacement_shows_both_names() {
        let before = l("И-255", "Рябцев Д.А.", "ОПБД");
        let after = l("И-255", "Тестов & Т.Т.", "ОПБД");
        let message = diff(&[before], &[after]).unwrap();
        assert!(message.contains("2 | ОПБД · Рябцев Д.А. → <i>Тестов &amp; Т.Т.</i>"));
    }
    #[test]
    fn permutation_is_not_a_change() {
        let a = l("И-255", "Иванова", "Русский");
        let b = l("И-255", "Зиатдинова", "Математика");
        assert!(diff(&[a.clone(), b.clone()], &[b, a]).is_none());
    }
    #[test]
    fn html_is_escaped() { assert_eq!(escape_html("A&B <C>"), "A&amp;B &lt;C&gt;"); }
}

/// User-facing formatting: supports individual aliases, codes and exact week dates.
pub fn format_user_schedule(
    lessons: &[Lesson], title: &str, teacher_mode: bool,
    aliases: &std::collections::HashMap<String, String>, show_codes: bool,
    week_start: Option<chrono::NaiveDate>,
) -> String {
    let slots = slot_map(lessons);
    if slots.is_empty() { return "⚠️ Ничего не найдено".into(); }
    let mut result = format!("📅 <b>{}</b>\n\n", escape_html(title));
    let days: BTreeSet<_> = slots.keys().map(|(day, _)| *day).collect();
    for day in days {
        if let Some(first) = week_start {
            let date = first + chrono::Duration::days((day - 1) as i64);
            result.push_str(&format!("<b>{}  {}</b>\n", date.format("%d.%m.%Y"), day_name(day)));
        } else {
            result.push_str(&format!("<b>{}</b>\n", day_name(day)));
        }
        let max = slots.keys().filter(|(d,_)| *d == day).map(|(_,n)| *n).max().unwrap_or(5).max(5);
        for n in 1..=max {
            let Some(lessons) = slots.get(&(day,n)) else {
                if !teacher_mode { result.push_str(&format!("{n} | —\n")); }
                continue;
            };
            let items: Vec<String> = lessons.iter().map(|lesson| {
                let formatted = if teacher_mode { escape_html(&subgroup_placeholders(&lesson.subject)) }
                    else { format_lesson_line(&lesson.subject, aliases, show_codes) };
                if teacher_mode { format!("<b>{}</b>: {formatted}", escape_html(&lesson.group)) }
                else { formatted }
            }).collect();
            result.push_str(&format!("{n} | {}\n", items.join(" / ")));
        }
        result.push('\n');
    }
    result
}

fn format_lesson_line(raw: &str, aliases: &std::collections::HashMap<String, String>, show_codes: bool) -> String {
    escape_html(&display_lesson_line(raw, aliases, show_codes))
}

pub fn subgroup_placeholders(raw: &str) -> Cow<'_, str> {
    let missing = |part: &str| matches!(part.trim(), "-" | "—");
    if raw.contains(" / ") && raw.split(" / ").any(missing) {
        let parts = raw.split(" / ").map(|part| if missing(part) { EMPTY_SUBGROUP } else { part });
        Cow::Owned(parts.collect::<Vec<_>>().join(" / "))
    } else {
        Cow::Borrowed(raw)
    }
}

pub fn display_lesson_line(raw: &str, aliases: &std::collections::HashMap<String, String>, show_codes: bool) -> String {
    if raw == "—" { return "—".into(); }
    let raw = subgroup_placeholders(raw);
    raw.split(" / ").map(|component| {
        let mut value = component.trim();
        if value == EMPTY_SUBGROUP { return EMPTY_SUBGROUP.into(); }
        let room = if let Some(open) = value.rfind('[') {
            if value.ends_with(']') {
                let room = value[open+1..value.len()-1].trim().to_owned();
                value = value[..open].trim();
                Some(room)
            } else { None }
        } else { None };
        // Keep the same intended code convention as RaspCommand's PREFIX_PATTERN.
        let mut code: Option<&str> = None;
        let mut name = value;
        if let Some((prefix, suffix)) = value.split_once(' ') {
            if prefix.chars().any(|c| c.is_ascii_digit()) && prefix.chars().all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '.') {
                code = Some(prefix);
                name = suffix;
            }
        }
        let mut display = aliases.get(&normalize(name)).cloned().unwrap_or_else(|| name.to_owned());
        if show_codes {
            if let Some(code) = code { display = format!("{code} {display}"); }
        }
        match room { Some(room) => format!("{display} [{room}]"), None => display }
    }).collect::<Vec<_>>().join(" / ")
}

#[cfg(test)]
mod user_format_tests {
    use super::*;
    #[test] fn user_alias_codes_and_html() {
        let mut aliases = std::collections::HashMap::new();
        aliases.insert("русс. язык".into(), "Русский & речь".into());
        let input = "ОД.01 Русс. язык [305]";
        assert_eq!(format_lesson_line(input, &aliases, false), "Русский &amp; речь [305]");
        assert_eq!(format_lesson_line(input, &aliases, true), "ОД.01 Русский &amp; речь [305]");
    }
}

/// Matches exact group name first, then unambiguous suffix/substring of its number,
/// preserving Java's convention (`255` -> `И-255`).
pub fn resolve_group(lessons: &[Lesson], input: &str) -> Vec<String> {
    let input = input.trim();
    if input.is_empty() { return Vec::new(); }

    let canonical: String = input.to_uppercase().chars().map(|ch| match ch {
        'A' => 'А', 'B' => 'В', 'E' => 'Е', 'K' => 'К', 'M' => 'М', 'H' => 'Н',
        'O' => 'О', 'P' => 'Р', 'C' => 'С', 'T' => 'Т', 'X' => 'Х', 'Y' => 'У',
        ' ' => '-',
        _ => ch,
    }).collect();
    let mut groups: Vec<_> = lessons.iter().map(|l| l.group.clone()).collect();
    groups.sort(); groups.dedup();
    if groups.is_empty() || groups.contains(&canonical) { return vec![canonical]; }

    let clean = |s: &str| normalize(s).replace([' ', '-'], "");
    let wanted = clean(&canonical);
    if wanted.is_empty() { return Vec::new(); }
    if let Some(exact) = groups.iter().find(|group| clean(group) == wanted) {
        return vec![exact.clone()];
    }
    groups.into_iter().filter(|group| clean(group).contains(&wanted)).collect()
}

#[cfg(test)]
#[test]
fn resolves_number_or_full_group_like_java() {
    let lesson = |group: &str| Lesson {
        group: group.into(), day: 1, number: 1, subject: String::new(), teacher: String::new(),
    };
    let lessons = [lesson("И-255"), lesson("И-255"), lesson("К-256")];
    assert_eq!(resolve_group(&lessons, "255"), ["И-255"]);
    assert_eq!(resolve_group(&lessons, "и 255"), ["И-255"]);
    assert_eq!(resolve_group(&lessons, "K-256"), ["К-256"]);
    assert_eq!(resolve_group(&[lesson("И-255"), lesson("К-255")], "255"), ["И-255", "К-255"]);
    assert_eq!(resolve_group(&[], "255"), ["255"]);
    assert!(resolve_group(&lessons, "999").is_empty());
}
