//! Drawing the live view. Every part gets the space that is left; if there is
//! none, it is not drawn. So any terminal size works.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::Line,
    widgets::{Block, BorderType, Clear, Widget},
};

use super::app::{App, Sort};
use crate::{
    checks::{self, Level, Reading, Unit},
    config::theme::{Border, Colors},
    output::format::{bytes, duration, value, word},
};

const KEYS: &str = "q quit  ? help  c/m sort  p pause  t theme  +/- speed";
const HELP: &[(&str, &str)] = &[
    ("c", "processes by CPU"),
    ("m", "processes by memory"),
    ("p", "pause / go on"),
    ("+ -", "update faster / slower"),
    ("t", "next color theme"),
    ("?", "this help"),
    ("q", "quit"),
];

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let buffer = frame.buffer_mut();
    let inside = frame_and_titles(buffer, area, app);
    match &app.sample {
        Some(sample) => {
            let rest = readings(buffer, inside, app, &sample.readings);
            let rest = network(buffer, rest, app);
            processes(buffer, rest, app);
        }
        None => put(buffer, inside, 0, 1, "Measuring…", Style::new().fg(app.colors().dim)),
    }
    if app.help {
        help(buffer, area, app);
    }
}

/// Writes one line of text inside `area`, cut at its right edge.
fn put(buffer: &mut Buffer, area: Rect, row: u16, column: u16, text: &str, style: Style) {
    if row < area.height && column < area.width {
        let (x, y) = (area.x + column, area.y + row);
        buffer.set_stringn(x, y, text, usize::from(area.width - column), style);
    }
}

/// The part of `area` below its first `rows` rows.
fn below(area: Rect, rows: u16) -> Rect {
    let rows = rows.min(area.height);
    Rect { y: area.y + rows, height: area.height - rows, ..area }
}

/// The color of a level. Without colors, critical is reversed.
fn level_style(colors: &Colors, level: Level) -> Style {
    let style = Style::new().fg(colors.level(level));
    match level {
        Level::Critical if colors.critical == Color::Reset => {
            style.add_modifier(Modifier::REVERSED | Modifier::BOLD)
        }
        Level::Critical => style.add_modifier(Modifier::BOLD),
        _ => style,
    }
}

fn frame_and_titles(buffer: &mut Buffer, area: Rect, app: &App) -> Rect {
    let colors = app.colors();
    let dim = Style::new().fg(colors.dim);
    let name = Style::new().fg(colors.accent).add_modifier(Modifier::BOLD);
    let mut status = Vec::new();
    if let Some(sample) = &app.sample {
        if let Some(uptime) = sample.uptime.filter(|_| area.width >= 60) {
            status.push(ratatui::text::Span::styled(format!(" up {} ", duration(uptime)), dim));
        }
        let level = checks::worst(&sample.readings);
        status.push(format!(" {} ", word(level)).into());
        if let Some(last) = status.last_mut() {
            last.style = level_style(&colors, level);
        }
    }
    let (note, note_style) = match &app.note {
        Some(note) => (note.as_str(), Style::new().fg(colors.accent)),
        None if app.paused => ("PAUSED (p: go on)", Style::new().fg(colors.warning)),
        None => (KEYS, dim),
    };
    let mut block = match app.border {
        Border::Rounded => Block::bordered().border_type(BorderType::Rounded),
        Border::Plain => Block::bordered(),
        // Only the title lines stay.
        Border::None => Block::new(),
    };
    block = block
        .border_style(dim)
        .title_top(Line::styled(format!(" codeblue · {} ", app.server), name))
        .title_top(Line::from(status).right_aligned())
        .title_bottom(Line::styled(format!(" {note} "), note_style));
    let inside = block.inner(area);
    block.render(area, buffer);
    // One empty column on both sides.
    let side = u16::from(inside.width > 2);
    Rect { x: inside.x + side, width: inside.width - 2 * side, ..inside }
}

/// One line per check. Returns the space below.
fn readings(buffer: &mut Buffer, area: Rect, app: &App, readings: &[Reading]) -> Rect {
    let mut shown: Vec<&Reading> = readings.iter().collect();
    let hidden = shown.len().saturating_sub(usize::from(area.height));
    if hidden > 0 {
        // Not enough room: the worst ones must be visible.
        shown.sort_by_key(|reading| std::cmp::Reverse(reading.level));
        shown.truncate(usize::from(area.height));
    }
    let label = shown.iter().map(|r| r.label.chars().count()).max().unwrap_or(0).min(16) as u16;
    let widest = shown.iter().map(|r| words(r)).filter(|w| *w <= LONG).max().unwrap_or(0);
    for (row, reading) in (0..).zip(&shown) {
        check_line(buffer, area, row, (label, widest), app, reading);
    }
    below(area, shown.len() as u16)
}

/// A longer detail gets no graph.
const LONG: u16 = 34;

fn words(reading: &Reading) -> u16 {
    reading.detail.chars().count() as u16
}

/// `label  bar  value  level  graph  detail`; what does not fit is left out.
/// `widths`: of the names and of the details.
fn check_line(
    buffer: &mut Buffer,
    area: Rect,
    row: u16,
    widths: (u16, u16),
    app: &App,
    reading: &Reading,
) {
    let (label, widest) = widths;
    let colors = app.colors();
    let (dim, style) = (Style::new().fg(colors.dim), level_style(&colors, reading.level));
    let name: String = reading.label.chars().take(usize::from(label)).collect();
    put(buffer, area, row, 0, &name, Style::new());

    const VALUE: u16 = 8;
    const WORD: u16 = 8;
    let fixed = label + 1 + VALUE + 2 + WORD;
    let bar = area.width.saturating_sub(fixed + 1).min(24.max(area.width / 4));
    let mut column = label + 1;
    let Some(number) = reading.value else {
        put(buffer, area, row, column, "unknown", style);
        put(buffer, area, row, column + 9, &reading.detail, dim);
        return;
    };
    let full = reading.full();
    if bar >= 4 {
        draw_bar(buffer, area, row, column, bar, reading, number / full, &colors);
        column += bar + 1;
    }
    let text = format!("{:>8}", value(number, reading.unit));
    put(buffer, area, row, column, &text, Style::new());
    column += VALUE + 2;
    put(buffer, area, row, column, word(reading.level), style);
    column += WORD + 2;
    let left = area.width.saturating_sub(column);
    // All graphs have the same width, so they stand below each other. A very
    // long detail (an error) takes the place of its graph.
    let graph = left.saturating_sub(widest + 2).min(40);
    let graph = if words(reading) > LONG { 0 } else { graph };
    if graph >= 6 {
        let graph_text = app.history.graph(&reading.id, full, usize::from(graph));
        put(buffer, area, row, column, &graph_text, Style::new().fg(colors.accent));
        column += graph + 2;
    }
    put(buffer, area, row, column, &reading.detail, dim);
}

/// The bar, with marks at your warning and critical limits.
#[allow(clippy::too_many_arguments)]
fn draw_bar(
    buffer: &mut Buffer,
    area: Rect,
    row: u16,
    column: u16,
    width: u16,
    reading: &Reading,
    part: f64,
    colors: &Colors,
) {
    let cells = |part: f64| (part.clamp(0.0, 1.0) * f64::from(width)).round() as u16;
    let filled = cells(part);
    let mark = |limit: f64| cells(limit / reading.full()).min(width - 1);
    let style = Style::new().fg(colors.level(reading.level));
    let dim = Style::new().fg(colors.dim);
    let marks = reading.unit != Unit::State;
    for cell in 0..width {
        let (text, style) = if cell < filled {
            ("█", style)
        } else if marks && cell == mark(reading.critical) {
            ("┃", Style::new().fg(colors.critical))
        } else if marks && cell == mark(reading.warning) {
            ("│", Style::new().fg(colors.warning))
        } else {
            ("░", dim)
        };
        put(buffer, area, row, column + cell, text, style);
    }
}

fn network(buffer: &mut Buffer, area: Rect, app: &App) -> Rect {
    let Some(speed) = app.sample.as_ref().and_then(|sample| sample.network) else { return area };
    let text = format!("↓ {}/s   ↑ {}/s", bytes(speed.down as u64), bytes(speed.up as u64));
    put(buffer, area, 0, 0, "Network", Style::new());
    put(buffer, area, 0, 9, &text, Style::new().fg(app.colors().accent));
    below(area, 1)
}

/// The top processes, as many as fit.
fn processes(buffer: &mut Buffer, area: Rect, app: &App) {
    let Some(sample) = &app.sample else { return };
    let area = below(area, 1); // an empty line
    if area.height < 2 {
        return;
    }
    let colors = app.colors();
    let (accent, dim) = (Style::new().fg(colors.accent), Style::new().fg(colors.dim));
    let heading = |sorted: bool| if sorted { accent.add_modifier(Modifier::BOLD) } else { dim };
    put(buffer, area, 0, 0, "    PID", dim);
    put(buffer, area, 0, 8, "   CPU", heading(app.sort == Sort::Cpu));
    put(buffer, area, 0, 15, "    MEMORY", heading(app.sort == Sort::Memory));
    put(buffer, area, 0, 27, "PROCESS", dim);
    for (row, process) in (1..area.height).zip(&sample.processes) {
        put(buffer, area, row, 0, &format!("{:>7}", process.pid), dim);
        put(buffer, area, row, 8, &format!("{:>5.1}%", process.cpu), Style::new());
        put(buffer, area, row, 15, &format!("{:>10}", bytes(process.memory)), Style::new());
        put(buffer, area, row, 27, &process.name, Style::new());
    }
}

fn help(buffer: &mut Buffer, area: Rect, app: &App) {
    let accent = Style::new().fg(app.colors().accent);
    let popup = area.centered(
        ratatui::layout::Constraint::Length(36),
        ratatui::layout::Constraint::Length(HELP.len() as u16 + 2),
    );
    Clear.render(popup, buffer);
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(accent);
    let block = block.title(" Keys (any key closes) ");
    let inside = block.inner(popup);
    block.render(popup, buffer);
    for (row, (key, text)) in (0..).zip(HELP) {
        put(buffer, inside, row, 1, key, accent.add_modifier(Modifier::BOLD));
        put(buffer, inside, row, 6, text, Style::new());
    }
}

#[cfg(test)]
mod tests {
    use ratatui::{Terminal, backend::TestBackend};

    use super::*;
    use crate::ui::app::tests::{app, press, sample};

    fn screen(app: &App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().to_string()
    }

    #[test]
    fn shows_everything_on_a_normal_terminal() {
        let (mut app, _control) = app("");
        assert!(screen(&app, 100, 24).contains("Measuring…"));
        app.on_sample(sample());
        let text = screen(&app, 100, 24);
        for part in [
            "codeblue · web",
            "up 1d 2h",
            "CRITICAL",
            "95.0%",
            "16 cores",
            "could not check /",
            "↓ 1.5 KiB/s   ↑ 10 B/s",
            "postgres",
            "256.0 MiB",
            "q quit",
        ] {
            assert!(text.contains(part), "no {part:?} in\n{text}");
        }
    }

    #[test]
    fn small_terminals_keep_the_important_part() {
        let (mut app, _control) = app("");
        app.on_sample(sample());
        let text = screen(&app, 40, 10);
        assert!(text.contains("95.0%  CRITICAL") && text.contains("postgres"), "{text}");
        // Room for one check only: it must be the critical one.
        assert!(screen(&app, 40, 3).contains("95.0%"));
    }

    #[test]
    fn every_size_theme_and_popup_draws() {
        for border in ["rounded", "plain", "none"] {
            let (mut app, _control) = app(&format!("[theme]\nborder = \"{border}\""));
            for _ in 0..2 {
                for (width, height) in (1..90).step_by(3).flat_map(|w| (1..16).map(move |h| (w, h)))
                {
                    screen(&app, width, height);
                }
                app.on_sample(sample());
                press(&mut app, 't');
                press(&mut app, '?');
            }
        }
    }

    #[test]
    fn critical_is_visible_without_colors() {
        let (mut app, _control) = app("[theme]\npreset = \"mono\"");
        app.on_sample(sample());
        assert!(
            level_style(&app.colors(), Level::Critical).add_modifier.contains(Modifier::REVERSED)
        );
    }
}
