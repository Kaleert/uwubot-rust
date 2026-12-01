use crate::schedule::Lesson;
use anyhow::{bail, Context, Result};
use calamine::{open_workbook_auto_from_rs, Data, Dimensions, Reader, Sheets};
use chrono::Datelike;
use regex::Regex;
use std::{collections::{BTreeMap, BTreeSet}, io::Cursor};

#[derive(Debug)]
pub struct Bundle { pub lessons: Vec<Lesson>, pub bells: String, pub date_range: String, pub week_start: Option<chrono::NaiveDate> }

fn value(data: Option<&Data>) -> String {
    match data {
        Some(Data::String(s)) => s.trim().to_owned(),
        Some(Data::Float(f)) if f.fract() == 0.0 => format!("{f:.0}"),
        Some(Data::Float(f)) => format!("{f}"),
        Some(Data::Int(i)) => i.to_string(),
        Some(Data::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}
fn clean(s: &str) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if ["-", "'", "`", "."].contains(&t.as_str()) { "".into() } else { t }
}
fn day_number(s: &str) -> Option<u8> {
    let text = s.to_lowercase();
    ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"]
        .iter().position(|day| text.contains(day)).map(|i| (i + 1) as u8)
}
fn number(s: &str) -> Option<i32> { s.trim().parse::<f64>().ok().map(|x| x as i32).filter(|x| *x > 0 && *x < 30) }
fn item(s: &str, room: &str) -> String {
    if s.is_empty() { crate::schedule::EMPTY_SUBGROUP.into() } else if room.is_empty() { s.into() } else { format!("{} [{}]", s, room) }
}

fn excel(data: &[u8]) -> Result<Sheets<Cursor<&[u8]>>> {
    let workbook = open_workbook_auto_from_rs(Cursor::new(data)).context("Не удалось открыть Excel")?;
    if !matches!(workbook, Sheets::Xls(_) | Sheets::Xlsx(_)) {
        bail!("Поддерживаются файлы XLS и XLSX");
    }
    Ok(workbook)
}

fn merged_cells(book: &mut Sheets<Cursor<&[u8]>>) -> Result<Vec<Dimensions>> {
    match book {
        Sheets::Xls(book) => book.worksheet_merge_cells_at(0).context("Отсутствует первый лист"),
        Sheets::Xlsx(book) => Ok(book.worksheet_merge_cells_at(0).context("Отсутствует первый лист")??),
        _ => bail!("Поддерживаются файлы XLS и XLSX"),
    }
}

pub fn parse_workbook(data: &[u8]) -> Result<Bundle> {
    let mut book = excel(data)?;
    let range = book.worksheet_range_at(0).context("Отсутствует первый лист")??;
    let (first_row, first_col) = range.start().context("Пустой лист расписания")?;
    let merged_subjects: BTreeSet<_> = merged_cells(&mut book)?
        .into_iter()
        .filter(|region| region.end.1 >= region.start.1 + 2)
        .map(|region| region.start)
        .collect();
    let group_re = Regex::new(r"(?i)^[а-яa-z]{1,3}[- ]?\d{2,4}[а-я]?$" )?;
    let date_re = Regex::new(r"\d{2}\.\d{2}\.\d{4}")?;
    let date_range = (0..5).filter_map(|r| range.get((r, 0))).map(|v| value(Some(v))).find(|s| date_re.is_match(s)).unwrap_or_default();
    let first_date = date_re.find(&date_range)
        .and_then(|date| chrono::NaiveDate::parse_from_str(date.as_str(), "%d.%m.%Y").ok());
    let header = (0..20).find(|r| (0..range.width()).any(|c| group_re.is_match(&value(range.get((*r, c)))))).context("Нет заголовка с группами")?;
    let groups: Vec<(String, usize)> = (0..range.width()).filter_map(|c| {
        let g = value(range.get((header, c)));
        group_re.is_match(&g).then_some((g, c))
    }).collect();
    let Some((_, first_group_column)) = groups.first() else { bail!("Не обнаружены группы"); };
    let time_column = (1..*first_group_column)
        .find(|&col| (0..header).any(|r| value(range.get((r, col))).to_lowercase() == "время"))
        .unwrap_or(2);
    let number_column = time_column - 1;
    let mut lessons = Vec::new();
    let mut bells = BTreeMap::new();
    // A one-day worksheet puts the weekday in the title and starts with the lesson number.
    let mut current_day = if number_column == 0 {
        first_date.map(|date| date.weekday().number_from_monday() as u8)
            .or_else(|| day_number(&date_range))
    } else { None };
    let mut current_num = None;
    for r in (header + 1)..range.height() {
        if number_column != 0 {
            let weekday = value(range.get((r, 0)));
            if let Some(day) = day_number(&weekday) {
                current_day = Some(day);
                current_num = None;
            }
        }
        let raw_number = value(range.get((r, number_column)));
        let explicit_number = number(&raw_number);
        if let Some(n) = explicit_number { current_num = Some(n); }
        let (Some(day), Some(n)) = (current_day, current_num) else { continue; };
        // Companion rows contain teachers and must not be misidentified as new lessons.
        // Only accept rows carrying an explicit lesson number, or with content and a visible time cell.
        let time = clean(&value(range.get((r, time_column))));
        if explicit_number.is_none() && !time.contains(':') { continue; }
        if !time.is_empty() { bells.entry(day).or_insert_with(BTreeMap::new).entry(n).or_insert(time); }
        for (group, col) in &groups {
            let s1 = clean(&value(range.get((r, *col))));
            let room1 = clean(&value(range.get((r, col + 1))));
            let s2 = clean(&value(range.get((r, col + 2))));
            let room2 = clean(&value(range.get((r, col + 3))));
            if s1.is_empty() && s2.is_empty() { continue; }
            let t1 = clean(&value(range.get((r + 1, *col))));
            let t2 = clean(&value(range.get((r + 1, col + 2))));
            let same = s1 == s2 && room1 == room2 && !s1.is_empty();
            let wide = !s1.is_empty() && room1.is_empty() && s2.is_empty() && !room2.is_empty();
            let merged = merged_subjects.contains(&(first_row + r as u32, first_col + *col as u32));
            let subject = if same || wide || merged {
                item(&s1, if wide { &room2 } else { &room1 })
            } else {
                format!("{} / {}", item(&s1, &room1), item(&s2, &room2))
            };
            let teacher = if t1 == t2 || t2.is_empty() { t1 } else if t1.is_empty() { t2 } else { format!("{} / {}", t1, t2) };
            lessons.push(Lesson { group: group.clone(), day, number: n, subject, teacher });
        }
    }
    if lessons.is_empty() { bail!("Парсер вернул пустое расписание: обновление отменено"); }
    let mut bell_text = String::new();
    use std::fmt::Write;
    for (day, times) in bells {
        if !bell_text.is_empty() { bell_text.push_str("\n\n"); }
        bell_text.push_str(crate::schedule::day_name(day));
        for (number, time) in times {
            write!(bell_text, "\n{number}. {time}").expect("writing to String");
        }
    }
    let bells = bell_text;
    let week_start = first_date.and_then(|date| {
        date.checked_sub_days(chrono::Days::new(date.weekday().num_days_from_monday().into()))
    });
    Ok(Bundle { lessons, bells, date_range, week_start })
}

pub fn diagnostic_dump(data: &[u8]) -> Result<String> {
    use std::fmt::Write;

    let mut book = excel(data)?;
    let name = book.sheet_names().into_iter().next().context("Отсутствует первый лист")?;
    let cells = book.worksheet_range_at(0).context("Отсутствует первый лист")??;
    let formulas = book.worksheet_formula(&name)?;
    let merged = merged_cells(&mut book)?;
    let mut dump = format!("=== EXCEL DEEP DUMP ===\nЛист: {name}\nОбъединённые диапазоны: {}\n", merged.len());

    for area in merged {
        writeln!(dump, "{}:{}", cell_address(area.start), cell_address(area.end))?;
    }

    if let Some((first_row, first_col)) = cells.start() {
        for (row, col, value) in cells.used_cells() {
            let position = (first_row + row as u32, first_col + col as u32);
            write!(dump, "{}: {value:?}", cell_address(position))?;
            if let Some(formula) = formulas.get_value(position).filter(|formula| !formula.is_empty()) {
                write!(dump, " | формула: {formula}")?;
            }
            dump.push('\n');
        }
    }
    Ok(dump)
}

fn cell_address((row, mut col): (u32, u32)) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'A' + (col % 26) as u8));
        if col < 26 { break; }
        col = col / 26 - 1;
    }
    let column: String = letters.into_iter().rev().collect();
    format!("{column}{}", row + 1)
}

#[cfg(test)]
mod historical_tests {
    use super::*;
    use crate::schedule::{for_teacher, format_user_schedule, resolve_group};

    fn check_workbook(variable: &str, teacher_count: usize, known_lesson: (u8, i32, &str), displayed_date: &str) {
        let path = std::env::var_os(variable).unwrap_or_else(|| panic!("Set {variable} to the historical XLSX path"));
        let bundle = parse_workbook(&std::fs::read(path).unwrap()).unwrap();
        let groups: std::collections::BTreeSet<_> = bundle.lessons.iter().map(|lesson| &lesson.group).collect();
        assert_eq!(resolve_group(&bundle.lessons, "255"), ["И-255"]);
        let teacher = for_teacher(&bundle.lessons, "рябцев");
        assert_eq!(teacher.len(), teacher_count);
        assert!(teacher.iter().any(|lesson| lesson.group == "И-255" && lesson.day == known_lesson.0
            && lesson.number == known_lesson.1 && lesson.subject.contains(known_lesson.2)));
        let formatted = format_user_schedule(&teacher, "Рябцев", true, &Default::default(), true, bundle.week_start);
        assert!(formatted.contains(displayed_date));
        assert!(formatted.contains("<b>И-255</b>"));
        assert!(bundle.bells.contains("08:30"));
        if variable == "UWUBOT_XLSX_WEEK2" {
            assert_eq!(crate::cards::bell(&bundle.bells, 1, 1), Some((510, 600)));
            assert_eq!(crate::cards::bell(&bundle.bells, 6, 1), Some((480, 560)));
            let subject = |group: &str, day, number| {
                bundle.lessons.iter().find(|lesson| {
                    lesson.group == group && lesson.day == day && lesson.number == number
                }).unwrap().subject.as_str()
            };
            assert_eq!(subject("Д-231", 1, 2), "МДК.03.05 ДЛ с Пр. по ВЧ [302]");
            assert_eq!(subject("Д-231", 5, 2), "--- / СГ.02 ИЯ в ПД [130]");
            assert_eq!(subject("П-251", 1, 1), "ОП.07 Инф. и ИКТ в ПД [314] / ---");
        }
        println!("{variable}: {} занятий, {} групп, {} занятий Рябцева", bundle.lessons.len(), groups.len(), teacher.len());
    }

    #[test]
    #[ignore = "requires UWUBOT_XLSX_WEEK1 pointing to the original workbook"]
    fn week_one() {
        check_workbook("UWUBOT_XLSX_WEEK1", 4, (3, 1, "ОПБД"), "02.09.2026");
    }

    #[test]
    #[ignore = "requires UWUBOT_XLSX_WEEK2 pointing to the original workbook"]
    fn week_two() {
        check_workbook("UWUBOT_XLSX_WEEK2", 16, (1, 3, "ОС и С"), "07.09.2026");
    }
}

#[cfg(test)]
mod xls_tests {
    use super::*;

    #[test]
    fn reads_legacy_excel_with_day_specific_bells_and_merged_subjects() {
        let data = include_bytes!("../tests/fixtures/schedule.xls");
        let bundle = parse_workbook(data).unwrap();
        assert_eq!(bundle.week_start, chrono::NaiveDate::from_ymd_opt(2026, 11, 30));
        assert_eq!(bundle.lessons.len(), 2);
        assert_eq!(bundle.lessons[0].subject, "Математика [302]");
        assert_eq!(bundle.lessons[1].subject, "Информатика / ---");
        assert_eq!(crate::cards::bell(&bundle.bells, 1, 1), Some((510, 600)));
        assert_eq!(crate::cards::bell(&bundle.bells, 6, 1), Some((480, 560)));

        let dump = diagnostic_dump(data).unwrap();
        assert!(dump.contains("Лист: Расписание"));
        assert!(dump.contains("D7:F7") && dump.contains("A2:"));
        assert!(dump.contains("G7:") && dump.contains("формула: 300+2"), "{dump}");
    }
}
