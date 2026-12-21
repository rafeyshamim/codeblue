//! What the live view shows, and what each key changes. No drawing here.

use std::{sync::mpsc::Sender, time::Duration};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{
    history::History,
    sampler::{Control, Sample},
};
use crate::config::{
    Config,
    theme::{Border, Colors, PRESETS},
};

/// Steps of the `+` / `-` keys, in seconds.
const SPEEDS: &[f64] = &[0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Cpu,
    Memory,
}

pub struct App {
    pub server: String,
    pub sample: Option<Sample>,
    pub history: History,
    pub sort: Sort,
    pub paused: bool,
    pub help: bool,
    pub refresh: f64,
    pub border: Border,
    /// Short answer to the last key, shown at the bottom until the next key.
    pub note: Option<String>,
    themes: Vec<(&'static str, Colors)>,
    theme: usize,
    control: Sender<Control>,
}

impl App {
    pub fn new(config: &Config, server: String, control: Sender<Control>) -> Self {
        // Your theme first, then the presets.
        let mut themes = vec![(config.theme.name, config.theme.colors)];
        themes.extend(PRESETS.iter().filter(|(name, _)| *name != config.theme.name));
        Self {
            server,
            sample: None,
            history: History::default(),
            sort: Sort::Cpu,
            paused: false,
            help: false,
            refresh: config.ui.refresh,
            border: config.theme.border,
            note: None,
            themes,
            theme: 0,
            control,
        }
    }

    pub fn colors(&self) -> Colors {
        self.themes[self.theme].1
    }

    pub fn on_sample(&mut self, mut sample: Sample) {
        // One more may arrive just after `p`.
        if self.paused {
            return;
        }
        self.history.add(&sample.readings);
        sort(&mut sample, self.sort);
        self.sample = Some(sample);
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Flow {
        self.note = None;
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return if key.code == KeyCode::Char('c') { Flow::Quit } else { Flow::Continue };
        }
        if self.help && key.code != KeyCode::Char('q') {
            self.help = false; // any key closes the help
            return Flow::Continue;
        }
        match key.code {
            KeyCode::Char('q') => return Flow::Quit,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('c') => self.sort_by(Sort::Cpu),
            KeyCode::Char('m') => self.sort_by(Sort::Memory),
            KeyCode::Char('p' | ' ') => {
                self.paused = !self.paused;
                self.tell(if self.paused { Control::Pause } else { Control::Resume });
            }
            KeyCode::Char('t') => {
                self.theme = (self.theme + 1) % self.themes.len();
                let name = self.themes[self.theme].0;
                self.note = Some(if self.theme == 0 {
                    format!("theme: {name} (from your settings)")
                } else {
                    format!("theme: {name} (keep it: preset = \"{name}\" in [theme])")
                });
            }
            KeyCode::Char('+' | '=') => {
                self.set_speed(SPEEDS.iter().rev().find(|speed| **speed < self.refresh));
            }
            KeyCode::Char('-') => {
                self.set_speed(SPEEDS.iter().find(|speed| **speed > self.refresh));
            }
            _ => {}
        }
        Flow::Continue
    }

    fn sort_by(&mut self, by: Sort) {
        self.sort = by;
        if let Some(sample) = &mut self.sample {
            sort(sample, by);
        }
    }

    fn set_speed(&mut self, speed: Option<&f64>) {
        if let Some(speed) = speed {
            self.refresh = *speed;
            self.tell(Control::Every(Duration::from_secs_f64(*speed)));
        }
        self.note = Some(format!("update every {} s", self.refresh));
    }

    fn tell(&self, control: Control) {
        // Fails only while the program is ending.
        let _ = self.control.send(control);
    }
}

/// Highest first. Equal ones keep a fixed order, so lines do not jump around.
fn sort(sample: &mut Sample, by: Sort) {
    sample.processes.sort_by(|a, b| {
        let (cpu, memory) = (b.cpu.total_cmp(&a.cpu), b.memory.cmp(&a.memory));
        let order = match by {
            Sort::Cpu => cpu.then(memory),
            Sort::Memory => memory.then(cpu),
        };
        order.then(a.pid.cmp(&b.pid))
    });
}

#[cfg(test)]
pub mod tests {
    use std::sync::mpsc::{self, Receiver};

    use super::*;
    use crate::checks::{Level, Reading, Unit, network::Speed, processes::Process};

    pub fn app(settings: &str) -> (App, Receiver<Control>) {
        let (sender, control) = mpsc::channel();
        (App::new(&Config::parse(settings).unwrap(), "web".into(), sender), control)
    }

    pub fn sample() -> Sample {
        let reading = |id: &str, level, value, detail: &str| Reading {
            id: id.into(),
            label: id.into(),
            level,
            value,
            unit: Unit::Percent,
            warning: 75.0,
            critical: 90.0,
            hold: std::time::Duration::ZERO,
            detail: detail.into(),
        };
        let process =
            |pid, name: &str, cpu, memory| Process { pid, name: name.into(), cpu, memory };
        Sample {
            readings: vec![
                reading("CPU", Level::Critical, Some(95.0), "16 cores"),
                reading("Memory", Level::Ok, Some(40.0), "6.0 GiB of 15.0 GiB"),
                reading("Disk /", Level::Unknown, None, "could not check /"),
            ],
            processes: vec![
                process(1, "init", 0.0, 1 << 20),
                process(7, "postgres", 38.0, 1 << 28),
                process(9, "firefox", 2.0, 1 << 30),
            ],
            network: Some(Speed { down: 1536.0, up: 10.0 }),
            uptime: Some(93784),
        }
    }

    pub fn press(app: &mut App, key: char) -> Flow {
        app.on_key(KeyEvent::from(KeyCode::Char(key)))
    }

    #[test]
    fn sorts_processes() {
        let (mut app, _control) = app("");
        app.on_sample(sample());
        let first = |app: &App| app.sample.as_ref().unwrap().processes[0].name.clone();
        assert_eq!(first(&app), "postgres");
        press(&mut app, 'm');
        assert_eq!(first(&app), "firefox");
        app.on_sample(sample());
        assert_eq!(first(&app), "firefox"); // also for new samples
    }

    #[test]
    fn pause_speed_and_quit() {
        let (mut app, control) = app("[ui]\nrefresh = 3");
        press(&mut app, 'p');
        app.on_sample(sample());
        assert!(app.sample.is_none());
        press(&mut app, 'p');
        press(&mut app, '+');
        assert_eq!(app.refresh, 2.0);
        for _ in 0..20 {
            press(&mut app, '-');
        }
        assert_eq!(app.refresh, 60.0);
        let sent: Vec<Control> = control.try_iter().collect();
        assert_eq!(sent[..2], [Control::Pause, Control::Resume]);
        assert_eq!(sent[2], Control::Every(Duration::from_secs(2)));
        assert_eq!(press(&mut app, 'q'), Flow::Quit);
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(app.on_key(ctrl_c), Flow::Quit);
    }

    #[test]
    fn themes_go_round() {
        let (mut app, _control) = app("[theme]\naccent = \"red\"");
        let yours = app.colors();
        for _ in 0..PRESETS.len() {
            press(&mut app, 't');
            assert_ne!(app.colors(), yours);
        }
        press(&mut app, 't');
        assert_eq!(app.colors(), yours);
    }
}
