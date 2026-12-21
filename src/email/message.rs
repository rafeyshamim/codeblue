//! The words of the emails: plain text, and HTML with colors and bars. Mail
//! programs show the HTML; the text is for those that cannot.

use std::fmt::Write;

use super::Message;
use crate::{
    alerts::{Kind, Notice},
    checks::{self, Level, Reading, Unit, processes::Process},
    output::format::{bytes, clean, date_time, duration, value, word},
    service::report::History,
};

/// How many processes are listed.
const TOP: usize = 5;

/// One email for all `notices` (at least one).
pub fn alert(
    server: &str,
    notices: &[Notice],
    readings: &[Reading],
    processes: &[Process],
) -> Message {
    let worst = notices.iter().map(|notice| notice.level).max().unwrap_or(Level::Ok);
    let first = notices.iter().find(|notice| notice.level == worst).unwrap_or(&notices[0]);
    let more = match notices.len() {
        1 => String::new(),
        count => format!(" and {} more", count - 1),
    };
    let subject =
        clean(&format!("[{}] {server}: {}{more}", word(worst).to_uppercase(), first.title));
    let kicker = if worst == Level::Ok { "BACK TO NORMAL" } else { "ALERT" };

    let mut page = Page::new(server, worst, kicker, &format!("{}{more}", first.title));
    for notice in notices {
        let what = match notice.kind {
            Kind::Raised | Kind::Event => word(notice.level).to_uppercase(),
            Kind::Reminder => format!("STILL {}", word(notice.level).to_uppercase()),
            Kind::Recovered => "OK".into(),
        };
        let title = format!("{what}: {}", notice.title);
        page.notice(notice.level, &title, &format!("{} ({})", notice.detail, date_time(notice.at)));
    }
    if worst > Level::Ok {
        page.processes(processes);
    }
    page.readings(readings);
    page.finish(subject)
}

/// The daily or weekly report.
pub fn report(
    server: &str,
    history: &History,
    now: u64,
    readings: &[Reading],
    processes: &[Process],
) -> Message {
    let bad = |notice: &&Notice| matches!(notice.kind, Kind::Raised | Kind::Event);
    let problems = history.alerts.iter().filter(bad).count();
    let worst = checks::worst(readings);
    let news = match problems {
        0 => "no alerts".to_string(),
        1 => "1 alert".into(),
        count => format!("{count} alerts"),
    };
    let state = word(worst).to_lowercase();
    let subject = clean(&format!("[REPORT] {server}: {state} now, {news}"));

    let since = if history.since == 0 { now } else { history.since };
    let period = format!("{} to {}", date_time(since), date_time(now));
    let up = crate::uptime().map_or(String::new(), |time| format!(", up {}", duration(time)));
    let mut page = Page::new(server, worst, "REPORT", &format!("{state} now, {news}"));
    page.notice(worst, &format!("Report: {news}"), &(period + &up));
    page.readings(readings);
    if !history.sums.is_empty() {
        let mut rows = vec![];
        for (id, sum) in &history.sums {
            // The bar needs the scale of the check, which only the reading knows.
            let full = readings.iter().find(|reading| reading.id == *id).map(Reading::full);
            let level = readings.iter().find(|reading| reading.id == *id).map(|r| r.level);
            let bar = full.map(|full| Cell::Bar(sum.average() / full, level.unwrap_or(Level::Ok)));
            rows.push(vec![
                Cell::Text(clean(&sum.label)),
                bar.unwrap_or(Cell::Text(String::new())),
                Cell::Number(value(sum.average(), sum.unit)),
                Cell::Number(value(sum.highest, sum.unit)),
            ]);
        }
        page.table("Since the last report", &["Check", "", "Average", "Highest"], &rows);
    }
    if !history.alerts.is_empty() {
        let mut rows = vec![];
        for notice in &history.alerts {
            let level = if notice.kind == Kind::Recovered { Level::Ok } else { notice.level };
            rows.push(vec![
                Cell::Text(date_time(notice.at)),
                Cell::Level(level),
                Cell::Text(clean(&notice.title)),
            ]);
        }
        page.table("Alerts", &["When", "Level", "What"], &rows);
    }
    page.processes(processes);
    page.finish(subject)
}

/// The email of `codeblue test-mail`.
pub fn test(server: &str, readings: &[Reading]) -> Message {
    let mut page = Page::new(server, Level::Ok, "TEST EMAIL", "your email works");
    page.notice(Level::Ok, "Your email works", "codeblue can reach you here.");
    page.readings(readings);
    page.finish(clean(&format!("[OK] {server}: test email from codeblue")))
}

/// One cell of a table.
enum Cell {
    Text(String),
    /// Right-aligned in the HTML version.
    Number(String),
    Level(Level),
    /// A bar (0 to 1); only in the HTML version.
    Bar(f64, Level),
}

/// Builds the text and the HTML version side by side. The HTML uses tables and
/// inline styles only: mail programs remove most other things.
struct Page {
    text: String,
    html: String,
}

const FONT: &str = "font-family:-apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";

impl Page {
    /// `kicker`: a small word above the name; `headline`: below it.
    fn new(server: &str, level: Level, kicker: &str, headline: &str) -> Self {
        let (server, headline) = (clean(server), clean(headline));
        let html = format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\"></head>\
             <body style=\"margin:0;padding:0;background:#f3f4f6\">\
             <table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" \
             style=\"background:#f3f4f6\"><tr><td align=\"center\" style=\"padding:24px 12px\">\
             <table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" \
             style=\"max-width:680px;background:#ffffff;border-radius:10px;{FONT};color:#111827\">\
             <tr><td style=\"background:{};border-radius:10px 10px 0 0;padding:20px 24px;color:#ffffff\">\
             <div style=\"font-size:12px;font-weight:700;letter-spacing:1.5px\">{} · {}</div>\
             <div style=\"font-size:24px;font-weight:700;margin-top:4px\">{}</div>\
             <div style=\"font-size:15px;margin-top:4px\">{}</div></td></tr>\
             <tr><td style=\"padding:20px 24px\">",
            header(level),
            escape(kicker),
            escape(&word(level).to_uppercase()),
            escape(&server),
            escape(&headline),
        );
        Self { text: format!("{server}\n"), html }
    }

    fn notice(&mut self, level: Level, title: &str, detail: &str) {
        let (title, detail) = (clean(title), clean(detail));
        let _ = writeln!(self.text, "\n{title}\n  {detail}");
        let _ = write!(
            self.html,
            "<div style=\"border-left:4px solid {};background:#f9fafb;padding:10px 14px;\
             margin:0 0 10px;border-radius:0 6px 6px 0\"><div style=\"font-weight:700\">{}</div>\
             <div style=\"color:#4b5563;font-size:14px;margin-top:2px\">{}</div></div>",
            color(level),
            escape(&title),
            escape(&detail)
        );
    }

    fn table(&mut self, title: &str, heading: &[&str], rows: &[Vec<Cell>]) {
        // Text version: aligned columns, without bars.
        let text_cell = |cell: &Cell| match cell {
            Cell::Text(text) | Cell::Number(text) => Some(text.clone()),
            Cell::Level(level) => Some(word(*level).into()),
            Cell::Bar(..) => None,
        };
        let mut lines: Vec<Vec<String>> = vec![];
        let keep: Vec<bool> = (0..heading.len())
            .map(|column| !rows.iter().all(|row| matches!(row.get(column), Some(Cell::Bar(..)))))
            .collect();
        let shown = |cells: Vec<String>| -> Vec<String> {
            cells.into_iter().zip(&keep).filter(|(_, keep)| **keep).map(|(cell, _)| cell).collect()
        };
        lines.push(shown(heading.iter().map(|title| title.to_string()).collect()));
        for row in rows {
            lines.push(shown(row.iter().map(|cell| text_cell(cell).unwrap_or_default()).collect()));
        }
        let columns = lines.iter().map(Vec::len).max().unwrap_or(0);
        let widths: Vec<usize> = (0..columns)
            .map(|c| lines.iter().filter_map(|l| l.get(c)).map(|t| t.chars().count()).max())
            .map(Option::unwrap_or_default)
            .collect();
        let _ = writeln!(self.text, "\n{title}");
        for line in &lines {
            let mut out = String::new();
            for (cell, width) in line.iter().zip(&widths) {
                let _ = write!(out, "  {cell:<width$}");
            }
            let _ = writeln!(self.text, "{}", out.trim_end());
        }

        // HTML version.
        let _ = write!(
            self.html,
            "<div style=\"font-size:13px;font-weight:700;color:#6b7280;letter-spacing:1px;\
             margin:22px 0 8px\">{}</div><table role=\"presentation\" width=\"100%\" \
             cellpadding=\"0\" cellspacing=\"0\" style=\"border-collapse:collapse;font-size:14px\"><tr>",
            escape(&title.to_uppercase())
        );
        for (column, name) in heading.iter().enumerate() {
            let align = match rows.first().and_then(|row| row.get(column)) {
                Some(Cell::Number(_)) => "right",
                _ => "left",
            };
            let _ = write!(
                self.html,
                "<th align=\"{align}\" style=\"padding:6px 8px;border-bottom:2px solid #e5e7eb;\
                 color:#6b7280;font-weight:600;font-size:12px\">{}</th>",
                escape(name)
            );
        }
        self.html.push_str("</tr>");
        for row in rows {
            self.html.push_str("<tr>");
            for cell in row {
                let style = "padding:7px 8px;border-bottom:1px solid #f3f4f6";
                let _ = match cell {
                    Cell::Text(text) => {
                        write!(self.html, "<td style=\"{style}\">{}</td>", escape(text))
                    }
                    Cell::Number(text) => write!(
                        self.html,
                        "<td align=\"right\" style=\"{style};white-space:nowrap\">{}</td>",
                        escape(text)
                    ),
                    Cell::Level(level) => {
                        write!(self.html, "<td style=\"{style}\">{}</td>", pill(*level))
                    }
                    Cell::Bar(part, level) => {
                        write!(
                            self.html,
                            "<td style=\"{style};width:120px\">{}</td>",
                            bar(*part, *level)
                        )
                    }
                };
            }
            self.html.push_str("</tr>");
        }
        self.html.push_str("</table>");
    }

    fn readings(&mut self, readings: &[Reading]) {
        let mut rows = vec![];
        for reading in readings {
            let now = reading.value.map_or("?".into(), |number| value(number, reading.unit));
            let part = reading.value.unwrap_or(0.0) / reading.full();
            let bar = match reading.unit {
                Unit::State => Cell::Text(String::new()),
                _ => Cell::Bar(part, reading.level),
            };
            rows.push(vec![
                Cell::Text(clean(&reading.label)),
                bar,
                Cell::Number(now),
                Cell::Level(reading.level),
                Cell::Text(clean(&reading.detail)),
            ]);
        }
        self.table("All checks", &["Check", "", "Now", "Level", "Details"], &rows);
    }

    /// Names only: command lines may hold passwords.
    fn processes(&mut self, processes: &[Process]) {
        if processes.is_empty() {
            return;
        }
        let mut sorted: Vec<&Process> = processes.iter().collect();
        let mut top = |title: &str, order: fn(&Process, &Process) -> std::cmp::Ordering| {
            sorted.sort_by(|a, b| order(b, a));
            let mut rows = vec![];
            for process in sorted.iter().take(TOP) {
                rows.push(vec![
                    Cell::Text(clean(&process.name)),
                    Cell::Number(format!("{:.1}%", process.cpu)),
                    Cell::Number(bytes(process.memory)),
                    Cell::Number(process.pid.to_string()),
                ]);
            }
            self.table(title, &["Process", "CPU", "Memory", "ID"], &rows);
        };
        top("Most CPU", |a, b| a.cpu.total_cmp(&b.cpu));
        top("Most memory", |a, b| a.memory.cmp(&b.memory));
    }

    fn finish(mut self, subject: String) -> Message {
        self.text.push_str("\n-- \nSent by codeblue. No emails for a while: codeblue mute 2h\n");
        let _ = write!(
            self.html,
            "</td></tr><tr><td style=\"padding:14px 24px;border-top:1px solid #f3f4f6;\
             color:#9ca3af;font-size:12px\">Sent by codeblue. No emails for a while: \
             <code>codeblue mute 2h</code></td></tr></table></td></tr></table></body></html>"
        );
        Message { subject, text: self.text, html: self.html }
    }
}

/// The color of a level, for bars and marks.
fn color(level: Level) -> &'static str {
    match level {
        Level::Ok => "#22c55e",
        Level::Unknown => "#9ca3af",
        Level::Warning => "#eab308",
        Level::Critical => "#ef4444",
    }
}

/// Darker, so white text on it is easy to read.
fn header(level: Level) -> &'static str {
    match level {
        Level::Ok => "#15803d",
        Level::Unknown => "#4b5563",
        Level::Warning => "#a16207",
        Level::Critical => "#b91c1c",
    }
}

/// A small rounded label like `CRITICAL`.
fn pill(level: Level) -> String {
    let (background, text) = match level {
        Level::Ok => ("#dcfce7", "#166534"),
        Level::Unknown => ("#f3f4f6", "#374151"),
        Level::Warning => ("#fef9c3", "#854d0e"),
        Level::Critical => ("#fee2e2", "#991b1b"),
    };
    format!(
        "<span style=\"display:inline-block;padding:2px 9px;border-radius:999px;\
         background:{background};color:{text};font-size:12px;font-weight:700\">{}</span>",
        word(level).to_uppercase()
    )
}

/// A bar made of two table cells: Gmail and Outlook show these reliably.
fn bar(part: f64, level: Level) -> String {
    let percent = (part.clamp(0.0, 1.0) * 100.0).round() as u32;
    let cell = |width: u32, background: &str| {
        format!(
            "<td width=\"{width}%\" style=\"background:{background};height:8px;\
             font-size:0;line-height:0\">&nbsp;</td>"
        )
    };
    let mut cells = String::new();
    if percent > 0 {
        cells += &cell(percent, color(level));
    }
    if percent < 100 {
        cells += &cell(100 - percent, "#e5e7eb");
    }
    format!(
        "<table role=\"presentation\" width=\"120\" cellpadding=\"0\" cellspacing=\"0\" \
         style=\"border-collapse:collapse\"><tr>{cells}</tr></table>"
    )
}

/// Names come from outside: they must stay text in the HTML version.
fn escape(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    text.replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(kind: Kind, level: Level, title: &str) -> Notice {
        Notice { kind, level, title: title.into(), detail: "for 5m".into(), at: 0 }
    }

    #[test]
    fn writes_the_alert() {
        let process =
            |pid, name: &str, cpu, memory| Process { pid, name: name.into(), cpu, memory };
        let email = alert(
            "web",
            &[
                notice(Kind::Recovered, Level::Ok, "Disk / 40.0%"),
                notice(Kind::Raised, Level::Critical, "CPU 96.0%"),
            ],
            &[],
            &[process(1, "<b>bad", 90.0, 5), process(2, "big", 1.0, 1 << 30)],
        );
        assert_eq!(email.subject, "[CRITICAL] web: CPU 96.0% and 1 more");
        assert!(email.text.contains("CRITICAL: CPU 96.0%\n  for 5m ("));
        assert!(email.text.contains("OK: Disk / 40.0%"));
        assert!(email.text.contains("  <b>bad   90.0%  5 B      1"), "{}", email.text);
        assert!(email.html.contains("&lt;b&gt;bad") && !email.html.contains("<b>bad"));
    }

    #[test]
    fn writes_the_report() {
        let mut history = History::default();
        let config = crate::config::Config::parse("").unwrap();
        let readings = crate::checks::Checker::default().run(&config);
        history.add(1000, &readings, &[notice(Kind::Raised, Level::Critical, "CPU 96.0%")]);
        let email = report("web", &history, 2000, &readings, &[]);
        assert!(email.subject.starts_with("[REPORT] web: ") && email.subject.ends_with("1 alert"));
        for part in ["Average", "Highest", "Alerts", "CPU 96.0%", "Disk /"] {
            assert!(email.text.contains(part), "no {part} in {}", email.text);
        }
    }

    #[test]
    fn a_recovery_is_short() {
        let email = alert("web\nx", &[notice(Kind::Recovered, Level::Ok, "CPU 9.0%")], &[], &[]);
        assert_eq!(email.subject, "[OK] web?x: CPU 9.0%");
        assert!(!email.text.contains("Most CPU"));
    }
}
