//! Things that just happen: a restart, and programs ended by Linux because the
//! memory was full. Often the real reason why a website was gone.

use std::fs;

use serde::{Deserialize, Serialize};

use super::{Kind, Notice};
use crate::checks::Level;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct System {
    /// A new random id at every start of the computer.
    boot: String,
    /// Programs ended because of full memory, since the start.
    ended: u64,
}

impl System {
    pub fn read() -> Self {
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap_or_default();
        let ended = fs::read_to_string("/proc/vmstat").unwrap_or_default();
        let ended = ended.lines().find_map(|line| line.strip_prefix("oom_kill ")?.parse().ok());
        Self { boot: boot.trim().into(), ended: ended.unwrap_or(0) }
    }

    /// Takes over the values of `new` and tells what happened in between.
    pub fn update(&mut self, new: Self, now: u64, tell_restart: bool) -> Vec<Notice> {
        let old = std::mem::replace(self, new);
        if old.boot.is_empty() || self.boot.is_empty() {
            return Vec::new(); // the first time
        }
        let mut notices = Vec::new();
        let mut tell = |level, title: String, detail: &str| {
            notices.push(Notice {
                kind: Kind::Event,
                level,
                title,
                detail: detail.into(),
                at: now,
            });
        };
        let restarted = old.boot != self.boot;
        if restarted && tell_restart {
            tell(Level::Warning, "the server was restarted".into(), "codeblue is watching again");
        }
        let ended = self.ended.saturating_sub(if restarted { 0 } else { old.ended });
        if ended > 0 {
            let detail =
                "Linux ended them to save the system. See: journalctl -k -g 'killed process'";
            tell(Level::Critical, format!("memory was full, {ended} program(s) ended"), detail);
        }
        notices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_restarts_and_full_memory() {
        let system = |boot: &str, ended| System { boot: boot.into(), ended };
        let mut state = System::default();
        let mut update = |new, restart| -> Vec<Level> {
            state.update(new, 0, restart).iter().map(|notice| notice.level).collect()
        };
        assert_eq!(update(system("a", 3), true), []);
        assert_eq!(update(system("a", 3), true), []);
        assert_eq!(update(system("a", 4), true), [Level::Critical]);
        assert_eq!(update(system("b", 0), true), [Level::Warning]);
        assert_eq!(update(system("c", 1), false), [Level::Critical]);
        assert!(!System::read().boot.is_empty());
    }
}
