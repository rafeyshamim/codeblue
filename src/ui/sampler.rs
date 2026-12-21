//! The background thread that runs the checks for the live view.

use std::{
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

use super::Message;
use crate::{
    checks::{
        Checker, Reading,
        network::{Network, Speed},
        processes::{Process, Processes},
    },
    config::Config,
};

/// Everything measured in one round.
#[derive(Debug, Clone)]
pub struct Sample {
    pub readings: Vec<Reading>,
    pub processes: Vec<Process>,
    pub network: Option<Speed>,
    pub uptime: Option<u64>,
}

/// What the view asks the sampler to do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Every(Duration),
    Pause,
    Resume,
}

/// Starts the thread. It ends when the returned sender is dropped.
pub fn start(config: Config, output: Sender<Message>) -> Sender<Control> {
    let (sender, control) = mpsc::channel();
    thread::spawn(move || {
        let (mut checker, mut network, mut processes) =
            (Checker::default(), Network::default(), Processes::default());
        // First values to compare with; the first CPU check then takes 0.5 s.
        network.measure();
        processes.measure();
        let mut every = Duration::from_secs_f64(config.ui.refresh);
        let mut paused = false;
        let mut due = Instant::now();
        loop {
            if !paused && Instant::now() >= due {
                let sample = Sample {
                    readings: checker.run_live(&config),
                    processes: processes.measure(),
                    network: network.measure(),
                    uptime: crate::uptime(),
                };
                if output.send(Message::Sample(sample)).is_err() {
                    return;
                }
                due = Instant::now() + every;
            }
            let wait = if paused {
                control.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                control.recv_timeout(due.saturating_duration_since(Instant::now()))
            };
            match wait {
                Ok(Control::Every(time)) => {
                    every = time;
                    due = due.min(Instant::now() + every);
                }
                Ok(Control::Pause) => paused = true,
                Ok(Control::Resume) => paused = false,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    sender
}
