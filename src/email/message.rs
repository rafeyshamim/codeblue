//! The words of the emails, as plain text and as simple HTML.

use std::fmt::Write;

use super::Message;
use crate::{
    alerts::{Kind, Notice},
    checks::{self, Level, Reading, processes::Process},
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

    let mut page = Page::new(server);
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
    let subject = clean(&format!("[REPORT] {server}: {} now, {news}", word(worst).to_lowercase()));

    let mut page = Page::new(server);
    let since = if history.since == 0 { now } else { history.since };
    let period = format!("{} to {}", date_time(since), date_time(now));
    let up = crate::uptime().map_or(String::new(), |time| format!(", up {}", duration(time)));
    page.notice(worst, &format!("Report: {news}"), &(period + &up));
    page.readings(readings);
    if !history.sums.is_empty() {
        let mut rows = vec![vec!["Check".into(), "Average".into(), "Highest".into()]];
        for sum in history.sums.values() {
            let (average, highest) = (value(sum.average(), sum.unit), value(sum.highest, sum.unit));
            rows.push(vec![clean(&sum.label), average, highest]);
        }
        page.table("Since the last report", &rows);
    }
    if !history.alerts.is_empty() {
        let mut rows = vec![vec!["When".into(), "Level".into(), "What".into()]];
        for notice in &history.alerts {
            rows.push(vec![date_time(notice.at), word(notice.level).into(), clean(&notice.title)]);
        }
        page.table("Alerts", &rows);
    }
    page.processes(processes);
    page.finish(subject)
}

/// The email of `codeblue test-mail`.
pub fn test(server: &str, readings: &[Reading]) -> Message {
    let mut page = Page::new(server);
    page.notice(Level::Ok, "Your email works", "codeblue can reach you here.");
    page.readings(readings);
    page.finish(clean(&format!("[OK] {server}: test email from codeblue")))
}

/// Builds the text and the HTML version side by side.
struct Page {
    text: String,
    html: String,
}

impl Page {
    fn new(server: &str) -> Self {
        let server = clean(server);
        Self {
            text: format!("{server}\n"),
            html: format!(
                "<div style=\"font-family:sans-serif;max-width:640px\"><h2>{}</h2>",
                escape(&server)
            ),
        }
    }

    fn notice(&mut self, level: Level, title: &str, detail: &str) {
        let (title, detail) = (clean(title), clean(detail));
        let _ = writeln!(self.text, "\n{title}\n  {detail}");
        let _ = write!(
            self.html,
            "<p style=\"border-left:4px solid {};padding-left:10px\"><b>{}</b><br>{}</p>",
            color(level),
            escape(&title),
            escape(&detail)
        );
    }

    /// A table; the first row is the heading.
    fn table(&mut self, title: &str, rows: &[Vec<String>]) {
        let _ = writeln!(self.text, "\n{title}");
        let _ = write!(
            self.html,
            "<h3>{}</h3><table cellpadding=\"4\" style=\"border-collapse:collapse\">",
            escape(title)
        );
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
        let width = |column: usize| {
            rows.iter().filter_map(|row| row.get(column)).map(|cell| cell.chars().count()).max()
        };
        let widths: Vec<usize> = (0..columns).map(|column| width(column).unwrap_or(0)).collect();
        for (number, row) in rows.iter().enumerate() {
            let tag = if number == 0 { "th align=\"left\"" } else { "td" };
            self.html.push_str("<tr>");
            let mut line = String::new();
            for (cell, width) in row.iter().zip(&widths) {
                let _ = write!(line, "  {cell:<width$}");
                let _ = write!(self.html, "<{tag}>{}</{}>", escape(cell), &tag[..2]);
            }
            let _ = writeln!(self.text, "{}", line.trim_end());
            self.html.push_str("</tr>");
        }
        self.html.push_str("</table>");
    }

    fn readings(&mut self, readings: &[Reading]) {
        let mut rows = vec![vec!["Check".into(), "Now".into(), "Level".into(), "Details".into()]];
        for reading in readings {
            let now = reading.value.map_or("?".into(), |number| value(number, reading.unit));
            let detail = clean(&reading.detail);
            rows.push(vec![clean(&reading.label), now, word(reading.level).into(), detail]);
        }
        self.table("All checks", &rows);
    }

    /// Names only: command lines may hold passwords.
    fn processes(&mut self, processes: &[Process]) {
        if processes.is_empty() {
            return;
        }
        let mut sorted: Vec<&Process> = processes.iter().collect();
        let mut top = |title: &str, order: fn(&Process, &Process) -> std::cmp::Ordering| {
            sorted.sort_by(|a, b| order(b, a));
            let mut rows = vec![vec!["Process".into(), "CPU".into(), "Memory".into(), "ID".into()]];
            for process in sorted.iter().take(TOP) {
                let (cpu, memory) = (format!("{:.1}%", process.cpu), bytes(process.memory));
                rows.push(vec![process.name.clone(), cpu, memory, process.pid.to_string()]);
            }
            self.table(title, &rows);
        };
        top("Most CPU", |a, b| a.cpu.total_cmp(&b.cpu));
        top("Most memory", |a, b| a.memory.cmp(&b.memory));
    }

    fn finish(mut self, subject: String) -> Message {
        self.text.push_str("\n-- \nSent by codeblue. No emails for a while: codeblue mute 2h\n");
        self.html.push_str(
            "<p style=\"color:#6b7280;font-size:12px\">Sent by codeblue. \
             No emails for a while: <code>codeblue mute 2h</code></p></div>",
        );
        Message { subject, text: self.text, html: self.html }
    }
}

fn color(level: Level) -> &'static str {
    match level {
        Level::Ok => "#22c55e",
        Level::Unknown => "#6b7280",
        Level::Warning => "#eab308",
        Level::Critical => "#ef4444",
    }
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
