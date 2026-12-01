use crate::schedule::Lesson;
use chrono::{Datelike, NaiveDate, Timelike};
use std::{
    ffi::{c_int, c_uint, c_void},
    ptr,
};

pub fn rooms(subject: &str) -> impl Iterator<Item = &str> {
    subject
        .split('[')
        .skip(1)
        .filter_map(|part| part.split_once(']').map(|(room, _)| room.trim()))
        .filter(|room| !room.is_empty() && room.chars().count() <= 32)
}

pub fn subject(raw: &str) -> String {
    let mut result = String::new();
    let raw = crate::schedule::subgroup_placeholders(raw);
    let mut rest = raw.as_ref();
    while let Some((text, suffix)) = rest.split_once('[') {
        let Some((_, tail)) = suffix.split_once(']') else {
            break;
        };
        result.push_str(text);
        rest = tail;
    }
    result.push_str(rest);
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn bell(bells: &str, day: u8, number: i32) -> Option<(u32, u32)> {
    let mut lines = bells.lines().map(str::trim);
    let is_heading = |line: &str| (1..=7).any(|day| line == crate::schedule::day_name(day));
    // Archived schedules used one unsectioned list for the entire week.
    if lines.clone().find(|line| !line.is_empty()).is_some_and(is_heading) {
        lines.by_ref().find(|line| *line == crate::schedule::day_name(day))?;
    }
    let values = lines
        .take_while(|line| !is_heading(line))
        .find_map(|line| {
            let (n, rest) = line.split_once('.')?;
            (n.trim().parse::<i32>().ok()? == number).then_some(rest)
        })?;
    let mut parts = values.split(|c: char| !(c.is_ascii_digit() || c == ':'));
    let mut times = parts
        .by_ref()
        .filter_map(|part| chrono::NaiveTime::parse_from_str(part, "%H:%M").ok())
        .map(|time| time.hour() * 60 + time.minute());
    Some((times.next()?, times.next()?))
}

pub fn date_label(date: NaiveDate) -> String {
    let days = [
        "Понедельник",
        "Вторник",
        "Среда",
        "Четверг",
        "Пятница",
        "Суббота",
        "Воскресенье",
    ];
    let months = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    format!(
        "{} {} {}",
        days[date.weekday().num_days_from_monday() as usize],
        date.day(),
        months[date.month0() as usize]
    )
}

fn text(svg: &mut String, x: u32, y: u32, size: u32, color: &str, content: &str) {
    use std::fmt::Write;
    let content = crate::schedule::escape_html(
        &content
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>(),
    );
    let _ = write!(
        svg,
        "<text x='{x}' y='{y}' font-size='{size}' fill='{color}'>{content}</text>"
    );
}

fn wrap(s: &str, limit: usize) -> Vec<String> {
    let chars: Vec<_> = s.chars().collect();
    let mut rest = chars.as_slice();
    let mut lines = Vec::new();
    while rest.len() > limit {
        let split = rest[..limit]
            .iter()
            .rposition(|&ch| ch == ' ')
            .filter(|&i| i > 0)
            .unwrap_or(limit);
        lines.push(rest[..split].iter().collect());
        rest = &rest[split..];
        if rest.first() == Some(&' ') {
            rest = &rest[1..];
        }
    }
    lines.push(rest.iter().collect());
    lines
}

pub fn render(
    title: &str,
    week: NaiveDate,
    bells: &str,
    lessons: &[Lesson],
    compact: bool,
    group_mode: bool,
) -> anyhow::Result<Vec<u8>> {
    use std::fmt::Write;
    let width = 1080;
    let mut svg = String::from("<g font-family='DejaVu Sans'>");
    svg.push_str("<rect x='28' y='24' width='1024' height='112' rx='18' fill='#312349'/>");
    svg.push_str("<g font-weight='bold'>");
    text(&mut svg, 60, 76, 27, "#fffaf3", title);
    svg.push_str("</g>");
    let period = format!(
        "{} — {}",
        week.format("%d.%m"),
        (week + chrono::Days::new(6)).format("%d.%m.%Y")
    );
    text(&mut svg, 60, 112, 19, "#e8d5ee", &period);
    let mut y = 158;
    for day in 1..=7 {
        let mut rows: Vec<_> = lessons.iter().filter(|lesson| lesson.day == day).collect();
        if rows.is_empty() {
            continue;
        }
        rows.sort_by_key(|lesson| (lesson.number, &lesson.group, &lesson.subject));
        let date = week + chrono::Days::new(u64::from(day - 1));
        let _ = write!(
            svg,
            "<rect x='28' y='{y}' width='1024' height='43' rx='8' fill='#eadff0'/>"
        );
        text(&mut svg, 49, y + 29, 23, "#312349", &date_label(date));
        text(&mut svg, 882, y + 28, 17, "#635075", "Кабинет");
        y += 45;
        for (index, lesson) in rows.into_iter().enumerate() {
            let label = subject(&lesson.subject);
            let wrapped = wrap(&label, 45);
            let detail = if group_mode {
                &lesson.teacher
            } else {
                &lesson.group
            };
            let has_detail = !compact && !detail.trim().is_empty();
            let height = 18 + wrapped.len() as u32 * 28 + if has_detail { 24 } else { 0 };
            let background = if index % 2 == 0 { "#ffffff" } else { "#f3edf4" };
            let _ = write!(
                svg,
                "<rect x='28' y='{y}' width='1024' height='{height}' fill='{background}'/>"
            );
            text(
                &mut svg,
                55,
                y + 29,
                22,
                "#594375",
                &lesson.number.to_string(),
            );
            if let Some((start, end)) = bell(bells, lesson.day, lesson.number) {
                let fmt = |minutes: u32| format!("{:02}:{:02}", minutes / 60, minutes % 60);
                text(&mut svg, 100, y + 22, 17, "#675a73", &fmt(start));
                text(&mut svg, 100, y + 41, 17, "#675a73", &fmt(end));
            }
            for (i, line) in wrapped.iter().enumerate() {
                text(&mut svg, 214, y + 29 + i as u32 * 28, 23, "#292037", line);
            }
            if has_detail {
                text(
                    &mut svg,
                    214,
                    y + 29 + wrapped.len() as u32 * 28,
                    19,
                    "#675a73",
                    detail,
                );
            }
            let room = rooms(&lesson.subject).collect::<Vec<_>>().join(" / ");
            let room: String = room.chars().take(15).collect();
            text(&mut svg, 882, y + 28, 19, "#594375", &room);
            y += height;
        }
        y += 14;
    }
    if lessons.is_empty() {
        text(&mut svg, 44, y + 28, 24, "#64748b", "Пар нет");
        y += 72;
    }
    let height = y + 21;
    anyhow::ensure!(height <= 8800, "слишком высокая карточка расписания");
    let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='{height}'><rect width='100%' height='100%' fill='#f8f3ee'/>{svg}</g></svg>");
    png(&svg, width, height as i32)
}

#[link(name = "libcairo.so.2", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn cairo_image_surface_create(format: c_int, width: c_int, height: c_int) -> *mut c_void;
    fn cairo_surface_destroy(surface: *mut c_void);
    fn cairo_create(surface: *mut c_void) -> *mut c_void;
    fn cairo_destroy(context: *mut c_void);
    fn cairo_surface_write_to_png_stream(
        surface: *mut c_void,
        write: unsafe extern "C" fn(*mut c_void, *const u8, c_uint) -> c_int,
        closure: *mut c_void,
    ) -> c_int;
}
#[link(name = "librsvg-2.so.2", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn rsvg_handle_new_from_data(
        data: *const u8,
        len: usize,
        error: *mut *mut c_void,
    ) -> *mut c_void;
    fn rsvg_handle_render_cairo(handle: *mut c_void, context: *mut c_void) -> c_int;
}
#[link(name = "libgobject-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
extern "C" {
    fn g_object_unref(object: *mut c_void);
}

unsafe extern "C" fn write_png(output: *mut c_void, data: *const u8, count: c_uint) -> c_int {
    let output = &mut *output.cast::<Vec<u8>>();
    output.extend_from_slice(std::slice::from_raw_parts(data, count as usize));
    0
}

fn png(svg: &str, width: i32, height: i32) -> anyhow::Result<Vec<u8>> {
    let mut output = Vec::new();
    // All Cairo/RSVG objects are local to this thread and released before returning.
    unsafe {
        let handle = rsvg_handle_new_from_data(svg.as_ptr(), svg.len(), ptr::null_mut());
        anyhow::ensure!(!handle.is_null(), "некорректная разметка карточки");
        let surface = cairo_image_surface_create(0, width, height);
        let context = cairo_create(surface);
        let rendered = rsvg_handle_render_cairo(handle, context);
        let status = cairo_surface_write_to_png_stream(
            surface,
            write_png,
            (&mut output as *mut Vec<u8>).cast(),
        );
        cairo_destroy(context);
        cairo_surface_destroy(surface);
        g_object_unref(handle);
        anyhow::ensure!(
            rendered != 0 && status == 0,
            "не удалось отрисовать расписание"
        );
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bell_selects_the_day_before_the_lesson_number() {
        let bells = "ПЯТНИЦА\n1. 08:30-10:00\n2. 10:10-11:40\n\nСУББОТА\n1. 08:00-09:20";
        assert_eq!(bell(bells, 5, 1), Some((510, 600)));
        assert_eq!(bell(bells, 6, 1), Some((480, 560)));
        assert_eq!(bell(bells, 6, 2), None);
        assert_eq!(bell(bells, 7, 1), None);
    }

    #[test]
    fn png_with_cyrillic_and_bells() {
        let lesson = Lesson {
            group: "И-255".into(),
            day: 4,
            number: 1,
            subject: "Русский <язык> [212] / Математика [313]".into(),
            teacher: "Рябцев Д.А.".into(),
        };
        let bells = "1. 08:30 – 10:00";
        assert_eq!(rooms(&lesson.subject).collect::<Vec<_>>(), ["212", "313"]);
        assert_eq!(bell(bells, lesson.day, 1), Some((510, 600)));
        let image = render(
            "И-255",
            NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(),
            bells,
            &[lesson],
            false,
            true,
        )
        .unwrap();
        assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
    }
}
