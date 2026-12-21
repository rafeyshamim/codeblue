//! Running programs with their CPU and memory use, from `/proc/<pid>/stat`.

use std::{collections::HashMap, fs, time::Instant};

use crate::output::format::clean;

#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    /// Percent of the whole computer (all cores), like the CPU check.
    pub cpu: f64,
    /// Bytes in memory. Memory shared between programs counts for each of them.
    pub memory: u64,
}

/// Remembers the CPU time of every process; use is the difference to it.
#[derive(Debug, Default)]
pub struct Processes {
    last: Option<Instant>,
    /// By process id and start time (ids are used again).
    ticks: HashMap<(u32, u64), u64>,
}

/// The interesting fields of one `stat` file.
#[derive(Debug, PartialEq)]
struct Stat {
    name: String,
    ticks: u64,
    started: u64,
    pages: u64,
}

impl Processes {
    /// All processes, in no special order. CPU use is 0 on the first call.
    pub fn measure(&mut self) -> Vec<Process> {
        let now = Instant::now();
        let seconds = self.last.replace(now).map(|last| now.duration_since(last).as_secs_f64());
        let available =
            seconds.map(|s| s * setting(libc::_SC_CLK_TCK) * setting(libc::_SC_NPROCESSORS_ONLN));
        let page = setting(libc::_SC_PAGESIZE) as u64;
        let mut ticks = HashMap::with_capacity(self.ticks.len());
        let mut found = Vec::with_capacity(self.ticks.len());
        for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse().ok()) else {
                continue;
            };
            // A process may end at any moment: then it is just left out.
            let Ok(bytes) = fs::read(entry.path().join("stat")) else { continue };
            let Some(stat) = parse(&String::from_utf8_lossy(&bytes)) else { continue };
            let key = (pid, stat.started);
            // New since the last call: all its CPU time is recent.
            let before = self.ticks.get(&key).copied().unwrap_or(0);
            let used = stat.ticks.saturating_sub(before) as f64;
            let cpu = available.filter(|a| *a > 0.0).map_or(0.0, |a| used * 100.0 / a);
            ticks.insert(key, stat.ticks);
            found.push(Process {
                pid,
                name: clean(&stat.name),
                cpu: cpu.min(100.0),
                memory: stat.pages.saturating_mul(page),
            });
        }
        self.ticks = ticks;
        found
    }
}

/// `42 (my (odd) name) S 1 …`: the name may hold spaces and brackets, so the
/// numbers start after the last `)`.
fn parse(text: &str) -> Option<Stat> {
    let (start, end) = (text.find('(')?, text.rfind(')')?);
    let fields: Vec<&str> = text.get(end + 1..)?.split_whitespace().collect();
    // Field numbers as in `man proc_pid_stat`; the first one here is field 3.
    let field = |number: usize| fields.get(number - 3)?.parse::<u64>().ok();
    Some(Stat {
        name: text.get(start + 1..end)?.to_string(),
        ticks: field(14)?.saturating_add(field(15)?),
        started: field(22)?,
        pages: field(24)?,
    })
}

/// A fixed number of this system, like the memory page size.
fn setting(name: libc::c_int) -> f64 {
    // SAFETY: plain call without pointers; -1 means "not known".
    unsafe { libc::sysconf(name) }.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_odd_names() {
        let text = "42 (a) b (c) S 1 1 1 0 -1 4 0 0 0 0 30 12 0 0 20 0 1 0 777 9999 55 0";
        let stat = parse(text).unwrap();
        assert_eq!(stat, Stat { name: "a) b (c".into(), ticks: 42, started: 777, pages: 55 });
        assert_eq!(parse("42 (sh) S 1"), None);
        assert_eq!(parse(")("), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn finds_this_program() {
        let mut processes = Processes::default();
        assert!(processes.measure().iter().all(|process| process.cpu == 0.0));
        let start = Instant::now();
        while start.elapsed().as_millis() < 200 {}
        let me = processes.measure().into_iter().find(|p| p.pid == std::process::id()).unwrap();
        assert!(me.cpu > 0.0 && me.memory > 0, "{me:?}");
    }
}
