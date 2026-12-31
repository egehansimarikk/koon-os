//! The focus timer and the stopwatch. They count by the clock, so nothing runs
//! for them: the sidebar looks at them while they can be seen, and the end of a
//! lap has one timer.

use std::time::Duration;

use koon_core::impulse::Options;
use koon_core::locale::text;
use serde::{Deserialize, Serialize};

/// Both, as they are kept over a restart of the panel. Times are milliseconds
/// since 1970.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timers {
    pub focus: Focus,
    pub watch: Watch,
    /// They and their neighbours are folded into one line.
    pub collapsed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Focus {
    /// When this lap began, if it runs.
    started: Option<i64>,
    /// What had passed of it when it was last stopped.
    passed: i64,
    pub rest: bool,
    pub cycle: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watch {
    started: Option<i64>,
    passed: i64,
    /// The time on the watch at each.
    pub laps: Vec<i64>,
}

/// How long everything is, in seconds.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    focus: i64,
    rest: i64,
    long_rest: i64,
    cycles: u32,
}

impl Plan {
    pub fn of(options: &Options) -> Self {
        let seconds = |key: &str| {
            let value = options.number(&format!("time.pomodoro.{key}"));
            value.clamp(1., 86400.) as i64
        };
        let cycles = options.number("time.pomodoro.cyclesBeforeLongBreak");
        Self {
            focus: seconds("focus"),
            rest: seconds("breakTime"),
            long_rest: seconds("longBreak"),
            cycles: cycles.clamp(1., 100.) as u32,
        }
    }
}

impl Focus {
    pub fn runs(&self) -> bool {
        self.started.is_some()
    }

    pub fn is_long_rest(&self, plan: Plan) -> bool {
        self.rest && self.cycle + 1 >= plan.cycles
    }

    /// Milliseconds of this lap.
    pub fn length(&self, plan: Plan) -> i64 {
        1000 * if self.is_long_rest(plan) {
            plan.long_rest
        } else if self.rest {
            plan.rest
        } else {
            plan.focus
        }
    }

    /// Milliseconds that are left of it.
    pub fn left(&self, plan: Plan, now: i64) -> i64 {
        let running = self.started.map_or(0, |started| (now - started).max(0));
        (self.length(plan) - self.passed - running).max(0)
    }

    /// Whether there is anything to reset.
    pub fn used(&self) -> bool {
        self.runs() || self.passed > 0 || self.rest || self.cycle > 0
    }

    pub fn toggle(&mut self, now: i64) {
        match self.started.take() {
            Some(started) => self.passed += (now - started).max(0),
            None => self.started = Some(now),
        }
    }

    /// The lap that begins if this one is over by now.
    pub fn advance(&mut self, plan: Plan, now: i64) -> Option<String> {
        if !self.runs() || self.left(plan, now) > 0 {
            return None;
        }
        if self.rest {
            self.cycle = (self.cycle + 1) % plan.cycles;
        }
        self.rest = !self.rest;
        self.passed = 0;
        self.started = Some(now);
        let minutes = self.length(plan) / 60_000;
        let name = self.name(plan);
        let unit = text("minutes", "dakika");
        Some(format!("{name}: {minutes} {unit}"))
    }

    pub fn name(&self, plan: Plan) -> &'static str {
        if self.is_long_rest(plan) {
            text("Long break", "Uzun mola")
        } else if self.rest {
            text("Break", "Mola")
        } else {
            text("Focus", "Odaklan")
        }
    }

    /// Until this lap ends, if it runs.
    pub fn end(&self, plan: Plan, now: i64) -> Option<Duration> {
        let left = self.runs().then(|| self.left(plan, now))?;
        Some(Duration::from_millis(left.unsigned_abs()))
    }
}

impl Watch {
    pub fn runs(&self) -> bool {
        self.started.is_some()
    }

    pub fn time(&self, now: i64) -> i64 {
        self.passed + self.started.map_or(0, |started| (now - started).max(0))
    }

    pub fn toggle(&mut self, now: i64) {
        match self.started.take() {
            Some(started) => self.passed += (now - started).max(0),
            None => self.started = Some(now),
        }
    }

    pub fn lap(&mut self, now: i64) {
        if self.runs() && self.laps.len() < 999 {
            self.laps.push(self.time(now));
        }
    }
}

/// `24:59`, or `1:24:59`.
pub fn clock(milliseconds: i64) -> String {
    let seconds = milliseconds / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn path() -> std::path::PathBuf {
    koon_core::history::state_home().join("koon-shell/timers.json")
}

pub fn load() -> Timers {
    let file = std::fs::read_to_string(path()).ok();
    file.and_then(|file| serde_json::from_str(&file).ok())
        .unwrap_or_default()
}

/// Blocks.
pub fn save(timers: &Timers) -> std::io::Result<()> {
    let json = serde_json::to_string(timers)?;
    koon_core::atomic::edit(&path(), |_| Ok(json), || Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: Plan = Plan {
        focus: 60,
        rest: 10,
        long_rest: 30,
        cycles: 2,
    };

    #[test]
    fn laps_follow_each_other() {
        let mut focus = Focus::default();
        focus.toggle(0);
        assert_eq!(focus.left(PLAN, 20_000), 40_000);
        focus.toggle(20_000);
        // Stopped, so nothing passes.
        assert_eq!(focus.left(PLAN, 90_000), 40_000);
        assert_eq!(focus.advance(PLAN, 90_000), None);
        focus.toggle(100_000);
        assert!(focus.advance(PLAN, 139_999).is_none());
        assert!(focus.advance(PLAN, 140_000).is_some());
        assert_eq!((focus.rest, focus.length(PLAN)), (true, 10_000));
        focus.advance(PLAN, 150_000);
        assert_eq!((focus.rest, focus.cycle), (false, 1));
        focus.advance(PLAN, 210_000);
        // The one after the last is the long one.
        assert_eq!(focus.length(PLAN), 30_000);
        focus.advance(PLAN, 240_000);
        assert_eq!((focus.rest, focus.cycle), (false, 0));
    }

    #[test]
    fn a_watch_counts_only_while_it_runs() {
        let mut watch = Watch::default();
        watch.toggle(1000);
        watch.lap(3500);
        watch.toggle(5000);
        watch.lap(9000);
        assert_eq!((watch.time(9000), watch.laps), (4000, vec![2500]));
        assert_eq!(clock(3_725_000), "1:02:05");
        assert_eq!(clock(65_999), "01:05");
    }
}
