//! What the panel looks after now and then: whether there are updates, and
//! programs that do the same as the shell.

use std::time::Duration;

use koon_core::impulse::Options;
use koon_core::launch;
use koon_core::locale::text;
use koon_m3::Task;
use tokio::process::Command;

use crate::views::blocking;
use crate::{Message, Panel};

/// The login is busy enough.
const FIRST: Duration = Duration::from_secs(60);
const SETTLED: Duration = Duration::from_secs(8);
/// A server may not answer.
const PATIENCE: Duration = Duration::from_secs(180);

const TRAYS: [&str; 1] = ["kded6"];
const NOTIFIERS: [&str; 3] = ["mako", "dunst", "swaync"];

/// A new image that waits for the next start, and the Flatpaks with a newer
/// version. Downloads nothing but the lists.
async fn count() -> Option<u32> {
    let staged = tokio::fs::try_exists("/run/ostree/staged-deployment").await;
    let image = u32::from(staged.unwrap_or(false));
    let mut flatpak = Command::new("flatpak");
    flatpak
        .args(["remote-ls", "--updates", "--columns=ref"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let programs = match tokio::time::timeout(PATIENCE, flatpak.output()).await {
        Ok(Ok(output)) if output.status.success() => lines(&output.stdout),
        // Offline, or without Flatpak: what was known stays.
        _ if image == 0 => return None,
        _ => 0,
    };
    Some(image + programs)
}

fn lines(output: &[u8]) -> u32 {
    let text = String::from_utf8_lossy(output);
    text.lines().filter(|line| line.contains('/')).count() as u32
}

/// Programs of the session that take the shell's place.
fn rivals(o: &Options) -> Vec<(&'static str, Vec<(i32, String)>)> {
    let kinds = [
        ("conflictKiller.autoKillTrays", &TRAYS[..]),
        ("conflictKiller.autoKillNotificationDaemons", &NOTIFIERS[..]),
    ];
    let mut found = Vec::new();
    for (key, names) in kinds {
        let running = launch::in_session(names);
        if running.is_empty() {
            continue;
        }
        if o.enabled(key) {
            end(&running);
        } else {
            found.push((key, running));
        }
    }
    found
}

fn end(running: &[(i32, String)]) {
    for (pid, name) in running {
        log::info!("ending {name} ({pid}), which does the same as the shell");
        let pid = pid.to_string();
        let _ = std::process::Command::new("kill").arg(&pid).status();
    }
}

/// Asks with a notification. True: end them, and always from now on.
async fn ask(names: &str) -> Option<bool> {
    let title = text("Programs in conflict", "Çakışan programlar");
    let about = text(
        "does the same as Kōon Shell. Close it?",
        "Kōon Shell ile aynı işi yapıyor. Kapatılsın mı?",
    );
    let close = format!("close={}", text("Close", "Kapat"));
    let always = format!("always={}", text("Always close", "Hep kapat"));
    let asked = Command::new("notify-send")
        .args(["-a", "Kōon Shell", "-i", "dialog-warning-symbolic"])
        .args(["-A", &close, "-A", &always, title])
        .arg(format!("{names} {about}"))
        .kill_on_drop(true)
        .output();
    let output = asked.await.ok()?;
    match String::from_utf8_lossy(&output.stdout).trim() {
        "close" => Some(false),
        "always" => Some(true),
        _ => None,
    }
}

/// Once, when the session has settled.
pub fn look_for_rivals(o: &Options) -> Task<Message> {
    if std::env::var_os("KOON_OWNS_SESSION").is_none() {
        return Task::none();
    }
    let o = o.clone();
    let work = async move {
        tokio::time::sleep(SETTLED).await;
        for (key, running) in blocking(move || rivals(&o)).await.unwrap_or_default() {
            let names: Vec<&str> = running.iter().map(|(_, name)| name.as_str()).collect();
            let Some(always) = ask(&names.join(", ")).await else {
                continue;
            };
            blocking(move || {
                end(&running);
                if always && let Err(err) = Options::save(key, true.into()) {
                    log::error!("{key}: {err}");
                }
            })
            .await;
        }
    };
    Task::perform(work, |()| Message::Finished)
}

impl Panel {
    /// Counts again every `updates.checkInterval` minutes.
    pub fn follow_updates(&mut self) -> Task<Message> {
        let o = &self.config.impulse;
        if !o.enabled("updates.enableCheck") {
            self.updates_job = None;
            return Task::none();
        }
        let minutes = o.number("updates.checkInterval").clamp(15., 10_080.) as u64;
        if matches!(&self.updates_job, Some((every, _)) if *every == minutes) {
            return Task::none();
        }
        let counts = futures::stream::unfold(FIRST, move |wait| async move {
            tokio::time::sleep(wait).await;
            Some((count().await, Duration::from_secs(60 * minutes)))
        });
        let (task, job) = Task::job(counts, Message::Updates);
        self.updates_job = Some((minutes, job));
        task
    }

    /// The updates worth a word; 0 for none.
    pub fn updates_shown(&self) -> u32 {
        let o = &self.config.impulse;
        let advised = f64::from(self.updates) > o.number("updates.adviseUpdateThreshold");
        if o.enabled("updates.enableCheck") && advised {
            self.updates
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::panel;

    #[test]
    fn a_line_for_every_program() {
        let output = b"org.mozilla.firefox/x86_64/stable\norg.kde.Platform/x86_64/6.9\n\n";
        assert_eq!(lines(output), 2);
        assert_eq!(lines(b""), 0);
    }

    #[test]
    fn updates_are_told_from_a_number_on() {
        let mut panel = panel();
        panel.updates = 3;
        assert_eq!(panel.updates_shown(), 3);
        let set = |panel: &mut Panel, key, value| {
            panel.config.impulse = panel.config.impulse.with(key, value);
        };
        set(&mut panel, "updates.adviseUpdateThreshold", 3.into());
        assert_eq!(panel.updates_shown(), 0);
        set(&mut panel, "updates.adviseUpdateThreshold", 0.into());
        set(&mut panel, "updates.enableCheck", false.into());
        assert_eq!(panel.updates_shown(), 0);
    }
}
