//! The live view (`codeblue` without a command).
//!
//! ```text
//! keyboard thread ──┐
//!                   ├──▶ one channel ──▶ main thread: update App, draw
//! sampler thread ───┘
//! ```
//!
//! The main thread sleeps until something happens, so an idle view costs almost
//! nothing. A check that hangs (a dead network disk) only stops the sampler:
//! keys keep working.

mod app;
mod draw;
mod history;
mod sampler;

use std::{
    io::{self, IsTerminal},
    sync::mpsc,
    thread,
};

use anyhow::{Context, Result, bail};
use ratatui::crossterm::event::{self, Event};

use crate::config::{Config, theme};
use app::{App, Flow};
use sampler::Sample;

enum Message {
    Terminal(Event),
    /// The terminal is gone.
    Closed,
    Sample(Sample),
}

pub fn run(mut config: Config) -> Result<()> {
    if !io::stdout().is_terminal() || !io::stdin().is_terminal() {
        bail!("the live view needs a terminal; use `codeblue check` in scripts");
    }
    if std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
        (config.theme.name, config.theme.colors) = ("mono", theme::MONO);
    }
    let (sender, messages) = mpsc::channel();
    // Also restores the terminal if the program crashes.
    let mut terminal = ratatui::try_init().context("could not set up the terminal")?;
    let keys = sender.clone();
    thread::spawn(move || {
        while let Ok(event) = event::read() {
            if keys.send(Message::Terminal(event)).is_err() {
                return;
            }
        }
        let _ = keys.send(Message::Closed);
    });
    let control = sampler::start(config.clone(), sender);
    let mut app = App::new(&config, crate::server_name(&config), control);
    let result = main_loop(&mut terminal, &mut app, &messages);
    let restored = ratatui::try_restore();
    result?;
    restored.context("could not restore the terminal (type `reset`)")
}

fn main_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    messages: &mpsc::Receiver<Message>,
) -> Result<()> {
    loop {
        terminal.draw(|frame| draw::draw(frame, app))?;
        // Wait for one message, then take all others that are already there.
        let mut next = messages.recv().ok();
        while let Some(message) = next {
            match message {
                Message::Terminal(Event::Key(key)) if key.is_press() => {
                    if app.on_key(key) == Flow::Quit {
                        return Ok(());
                    }
                }
                Message::Terminal(_) => {} // a new size: just draw again
                Message::Closed => return Ok(()),
                Message::Sample(sample) => app.on_sample(sample),
            }
            next = messages.try_recv().ok();
        }
    }
}
