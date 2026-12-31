//! How busy the processor and the memory are.

use std::collections::VecDeque;
use std::time::Duration;

use futures::{SinkExt, Stream};

/// Shares are from 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub cpu: f32,
    pub memory: f32,
    pub swap: f32,
    /// In KiB; no swap is 0.
    pub memory_total: u64,
    pub swap_total: u64,
}

/// All and idle time since the start, in ticks.
fn times(stat: &str) -> Option<(u64, u64)> {
    let line = stat.lines().next()?.strip_prefix("cpu ")?;
    let times: Vec<u64> = line
        .split_whitespace()
        // The two after them are in the first two already.
        .take(8)
        .filter_map(|v| v.parse().ok())
        .collect();
    // Waiting for a disk is idle too.
    (times.len() >= 5).then(|| (times.iter().sum(), times[3] + times[4]))
}

fn memory(info: &str) -> Usage {
    let kib = |key: &str| {
        let line = info.lines().find_map(|line| line.strip_prefix(key));
        let number = line.and_then(|line| line.split_whitespace().next());
        number.and_then(|n| n.parse::<u64>().ok()).unwrap_or(0)
    };
    let used = |free: u64, total: u64| {
        if total == 0 {
            0.
        } else {
            total.saturating_sub(free) as f32 / total as f32
        }
    };
    let (memory_total, swap_total) = (kib("MemTotal:"), kib("SwapTotal:"));
    Usage {
        cpu: 0.,
        memory: used(kib("MemAvailable:"), memory_total),
        swap: used(kib("SwapFree:"), swap_total),
        memory_total,
        swap_total,
    }
}

/// The highest speed of the processor, such as `4.9 GHz`; empty if unknown.
/// Blocks.
pub fn top_speed() -> String {
    let cores = std::fs::read_dir("/sys/devices/system/cpu").into_iter();
    let speed = |core: std::fs::DirEntry| {
        let file = core.path().join("cpufreq/cpuinfo_max_freq");
        let khz = std::fs::read_to_string(file).ok()?;
        khz.trim().parse::<u64>().ok()
    };
    let most = cores.flatten().flatten().filter_map(speed).max();
    most.map_or_else(String::new, |khz| format!("{:.1} GHz", khz as f64 / 1e6))
}

/// Reads them every `interval`, which is at least a second.
pub fn stream(interval: Duration) -> impl Stream<Item = Usage> {
    let interval = interval.max(Duration::from_secs(1));
    crate::stream::channel(1, async move |mut output| {
        let read = async |path| tokio::fs::read_to_string(path).await.unwrap_or_default();
        let mut last = times(&read("/proc/stat").await);
        // The first ones soon.
        let mut wait = Duration::from_secs(1);
        loop {
            tokio::time::sleep(wait).await;
            wait = interval;
            let now = times(&read("/proc/stat").await);
            let mut usage = memory(&read("/proc/meminfo").await);
            if let (Some((all, idle)), Some((all_before, idle_before))) = (now, last) {
                let all = all.saturating_sub(all_before).max(1);
                let idle = idle.saturating_sub(idle_before).min(all);
                usage.cpu = 1. - idle as f32 / all as f32;
            }
            last = now;
            if output.send(usage).await.is_err() {
                return;
            }
        }
    })
}

/// The last ones, the newest at the end.
#[derive(Debug, Default)]
pub struct History(VecDeque<Usage>);

impl History {
    pub fn push(&mut self, usage: Usage, length: usize) {
        self.0.push_back(usage);
        while self.0.len() > length.max(2) {
            self.0.pop_front();
        }
    }

    pub fn last(&self) -> Option<Usage> {
        self.0.back().copied()
    }

    /// The commands of a path for `length` values, of which the newest is at
    /// the right: the line, and the area below it.
    pub fn graph(
        &self,
        value: fn(&Usage) -> f32,
        length: usize,
        (width, height): (f32, f32),
    ) -> (String, String) {
        use std::fmt::Write as _;
        if self.0.len() < 2 {
            return Default::default();
        }
        let step = width / (length.max(2) - 1) as f32;
        let first = width - step * (self.0.len() - 1) as f32;
        let mut line = String::new();
        for (i, usage) in self.0.iter().enumerate() {
            let x = first + step * i as f32;
            // The line is 2 px thick.
            let y = 1. + (1. - value(usage).clamp(0., 1.)) * (height - 2.);
            let command = if i == 0 { 'M' } else { 'L' };
            let _ = write!(line, "{command}{x:.1} {y:.1}");
        }
        let area = format!("{line}L{width:.1} {height:.1}L{first:.1} {height:.1}Z");
        (line, area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_is_read() {
        let stat = "cpu  100 0 50 800 50 0 0 0 7 7\ncpu0 1 2 3 4 5\n";
        assert_eq!(times(stat), Some((1000, 850)));
        assert_eq!(times(""), None);
        let info = "MemTotal: 16000 kB\nMemFree: 1 kB\nMemAvailable: 4000 kB\nSwapTotal: 0 kB\n";
        let usage = memory(info);
        assert_eq!((usage.memory, usage.swap), (0.75, 0.));
        assert_eq!(usage.memory_total, 16000);
    }

    #[test]
    fn the_newest_is_at_the_right() {
        let mut history = History::default();
        assert_eq!(history.graph(|u| u.cpu, 5, (100., 52.)).0, "");
        for cpu in [0.5, 1., 0.] {
            let usage = Usage {
                cpu,
                ..Usage::default()
            };
            history.push(usage, 3);
        }
        let (line, area) = history.graph(|u| u.cpu, 5, (100., 52.));
        assert_eq!(line, "M50.0 26.0L75.0 1.0L100.0 51.0");
        assert!(area.ends_with("L100.0 52.0L50.0 52.0Z"));
        history.push(Usage::default(), 3);
        assert_eq!(history.0.len(), 3);
    }
}
