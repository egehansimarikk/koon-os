//! koon-capture GUI: screenshot buttons and replay-buffer control.
//!
//! The replay buffer itself lives in `koon-capture --daemon`; this window is a
//! client of `org.koon.Capture` and starts the daemon on demand.

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use koon_ipc::{CaptureRequest, ReplayStatus};
use koon_m3::appearance::{Shared, theme_updates};
use koon_m3::koon_theme::ThemeFile;
use koon_m3::task::WindowCommand;
use koon_m3::{Dispatch, Kind, LogBuffer, LogModel, LogStream, LogTexts, Task, sync_model};
use slint::{ComponentHandle, SharedString, VecModel};

use crate::cli::{DEFAULT_REPLAY_SECONDS, REPLAY_LENGTHS, ShotKind, Target};
use crate::replay::{self, Backend, clips_dir};
use crate::shot::{self, Compositor, Shot, ShotError, Tools, screenshot_dir};
use crate::{Badge, Capture, CaptureWindow, LogRow, LogView, ShotButton, Tab, bind_shared, sync_shared};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
/// Time for the minimised window to disappear before capturing.
const HIDE_DELAY: Duration = Duration::from_millis(450);

#[derive(Debug, Clone)]
pub enum Message {
    Theme(ThemeFile),
    NextAppearance,
    /// The screenshot at this place in the list.
    Shoot(usize),
    Shot(Result<Shot, ShotError>),
    Poll,
    Status(Option<ReplayStatus>),
    /// The buffer length at this place in the list.
    SetLength(usize),
    ToggleReplay(bool),
    SaveReplay,
    ReplayDone(&'static str, Result<(), String>),
    ToggleLog,
    ClearLog,
    DismissNotice,
    Saved,
}

/// What this computer has, probed once.
#[derive(Debug, Clone, Copy)]
pub struct System {
    pub tools: Tools,
    pub compositor: Compositor,
    pub backend: Option<Backend>,
}

impl System {
    pub fn detect() -> Self {
        Self { tools: Tools::detect(), compositor: Compositor::detect(), backend: Backend::detect() }
    }
}

/// What the window's lists show.
#[derive(Default)]
struct Rows {
    tools: Rc<VecModel<Badge>>,
    shots: Rc<VecModel<ShotButton>>,
    log: LogModel<LogRow>,
}

pub struct App {
    shared: Shared,
    system: System,
    shooting: Option<ShotKind>,
    last_shot: Option<PathBuf>,
    /// `None` = daemon not running.
    replay: Option<ReplayStatus>,
    seconds: u32,
    replay_busy: Option<&'static str>,
    log: LogBuffer,
    log_open: bool,
    notice: Option<(Kind, String)>,
    rows: Rows,
}

impl App {
    pub fn new(shared: Shared, system: System) -> (Self, Task<Message>) {
        let app = Self {
            shared,
            system,
            shooting: None,
            last_shot: None,
            replay: None,
            seconds: DEFAULT_REPLAY_SECONDS,
            replay_busy: None,
            log: LogBuffer::default(),
            log_open: false,
            notice: None,
            rows: Rows::default(),
        };
        let boot = Task::batch([
            Task::perform(replay::status(), Message::Status),
            Task::every(POLL_INTERVAL, Message::Poll),
            Task::run(theme_updates(), Message::Theme),
        ]);
        (app, boot)
    }

    fn can_shoot(&self, kind: ShotKind) -> bool {
        let System { tools, compositor, .. } = self.system;
        let supported = kind != ShotKind::Window || compositor.supports_window();
        self.shooting.is_none() && supported && tools.missing_for(kind, compositor).is_none()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Theme(theme) => {
                self.shared.adopt(&theme);
                Task::none()
            }
            Message::NextAppearance => Task::perform(self.shared.next_mode(), |_| Message::Saved),
            Message::Shoot(index) => {
                let kind = ShotKind::ALL.get(index).copied().filter(|k| self.can_shoot(*k));
                let Some(kind) = kind else { return Task::none() };
                self.shooting = Some(kind);
                let System { tools, compositor, .. } = self.system;
                let shoot = async move {
                    tokio::time::sleep(HIDE_DELAY).await;
                    shot::take(kind, Target::default(), tools, compositor).await
                };
                // Get our own window out of the picture first.
                Task::batch([Task::window(WindowCommand::Minimize), Task::perform(shoot, Message::Shot)])
            }
            Message::Shot(result) => {
                self.shooting = None;
                match result {
                    Ok(shot) => {
                        if let Some(err) = &shot.clipboard_error {
                            self.log.push(LogStream::Stderr, format!("Clipboard: {err}"));
                        }
                        let msg = match (&shot.path, &shot.clipboard_error) {
                            (None, _) => "Copied to clipboard".into(),
                            (Some(path), Some(err)) => {
                                format!("Saved {} (clipboard unavailable: {err})", path.display())
                            }
                            (Some(path), None) if shot.copied => {
                                format!("Saved and copied to clipboard: {}", path.display())
                            }
                            (Some(path), None) => format!("Saved {}", path.display()),
                        };
                        self.log.push(LogStream::Stdout, &msg);
                        self.notice = Some((Kind::Ok, msg));
                        self.last_shot = shot.path.or(self.last_shot.take());
                    }
                    Err(ShotError::Cancelled) => self.log.info("Selection cancelled"),
                    Err(err) => {
                        self.log.push(LogStream::Stderr, err.to_string());
                        self.notice = Some((Kind::Err, format!("Screenshot failed: {err}")));
                    }
                }
                Task::window(WindowCommand::Attention)
            }
            Message::Poll => Task::perform(replay::status(), Message::Status),
            Message::Status(status) => {
                if let Some(s) = &status {
                    if let Some(old) = &self.replay
                        && !s.last_clip.is_empty()
                        && s.last_clip != old.last_clip
                    {
                        self.log.push(LogStream::Stdout, format!("Replay saved to {}", s.last_clip));
                        self.notice = Some((Kind::Ok, format!("Replay saved: {}", s.last_clip)));
                    }
                    if s.active && self.replay_busy.is_none() {
                        self.seconds = s.seconds;
                    }
                }
                self.replay = status;
                Task::none()
            }
            Message::SetLength(index) => {
                let Some(seconds) = REPLAY_LENGTHS.get(index) else { return Task::none() };
                self.seconds = *seconds;
                // Restart a running buffer with the new length.
                if self.replay.as_ref().is_some_and(|r| r.active) {
                    return self.update(Message::ToggleReplay(true));
                }
                Task::none()
            }
            Message::ToggleReplay(on) => {
                if self.replay_busy.is_some() {
                    return Task::none();
                }
                let seconds = self.seconds;
                if on {
                    self.replay_busy = Some("Starting");
                    self.log.info(format!("Starting {seconds} s replay buffer"));
                    Task::perform(async move { replay::ensure_started(seconds).await.map(drop) }, |r| {
                        Message::ReplayDone("start", r)
                    })
                } else {
                    self.replay_busy = Some("Stopping");
                    Task::perform(replay::control(CaptureRequest::StopReplay), |r| {
                        Message::ReplayDone("stop", r)
                    })
                }
            }
            Message::SaveReplay => {
                if self.replay_busy.is_some() {
                    return Task::none();
                }
                self.replay_busy = Some("Saving");
                self.log.info("Saving replay…");
                Task::perform(replay::control(CaptureRequest::SaveReplay), |r| Message::ReplayDone("save", r))
            }
            Message::ReplayDone(what, result) => {
                self.replay_busy = None;
                if let Err(err) = result {
                    self.log.push(LogStream::Stderr, &err);
                    self.notice = Some((Kind::Err, format!("Couldn't {what} the replay buffer: {err}")));
                }
                Task::perform(replay::status(), Message::Status)
            }
            Message::ToggleLog => {
                self.log_open = !self.log_open;
                Task::none()
            }
            Message::ClearLog => {
                self.log.clear();
                Task::none()
            }
            Message::DismissNotice => {
                self.notice = None;
                Task::none()
            }
            Message::Saved => Task::none(),
        }
    }

    // -----------------------------------------------------------------------
    // Window
    // -----------------------------------------------------------------------

    fn sync_shots(&self, capture: &Capture<'_>) {
        let System { tools, compositor, .. } = self.system;
        let mut badges: Vec<_> =
            [(tools.grim, "grim"), (tools.wl_copy, "wl-copy")]
                .into_iter()
                .map(|(present, name)| {
                    if present { badge(Kind::Ok, name) } else { badge(Kind::Warn, format!("{name} missing")) }
                })
                .collect();
        if !compositor.supports_window() {
            badges.push(badge(Kind::Idle, "No active window"));
        }
        sync_model(&self.rows.tools, badges);
        let shots = ShotKind::ALL.map(|kind| ShotButton {
            text: kind.label().into(),
            enabled: self.can_shoot(kind),
            busy: self.shooting == Some(kind),
        });
        sync_model(&self.rows.shots, shots.into());
        let last = self.last_shot.as_ref().map(|p| p.display().to_string());
        capture.set_last_shot(last.unwrap_or_default().into());
    }

    fn sync_replay(&self, capture: &Capture<'_>) {
        capture.set_daemon(match &self.replay {
            Some(r) if r.active => badge(Kind::Ok, "Replay running"),
            Some(_) => badge(Kind::Info, "Daemon idle"),
            None => badge(Kind::Idle, "Daemon off"),
        });
        capture.set_replay_active(self.replay.as_ref().is_some_and(|r| r.active));
        capture.set_replay_ready(self.system.backend.is_some() && self.replay_busy.is_none());
        capture.set_replay_busy(self.replay_busy.unwrap_or_default().into());
        let length = REPLAY_LENGTHS.iter().position(|s| *s == self.seconds);
        capture.set_length(length.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1));
        let clip = self.replay.as_ref().map(|r| r.last_clip.as_str());
        capture.set_last_clip(clip.unwrap_or_default().into());
    }
}

fn badge(kind: Kind, text: impl Into<SharedString>) -> Badge {
    Badge { text: text.into(), kind: kind.into() }
}

/// Makes the window and connects it to `dispatch`.
pub fn window(app: &App, dispatch: Dispatch<Message>) -> Result<CaptureWindow, slint::PlatformError> {
    let ui = CaptureWindow::new()?;
    let send = |message: Message| {
        let dispatch = dispatch.clone();
        move || dispatch.send(message.clone())
    };
    let choose = |message: fn(usize) -> Message| {
        let dispatch = dispatch.clone();
        move |index: i32| {
            if let Ok(index) = usize::try_from(index) {
                dispatch.send(message(index));
            }
        }
    };
    bind_shared(&ui, &app.shared, |_| {}, send(Message::NextAppearance));

    let capture = ui.global::<Capture>();
    capture.set_tools(app.rows.tools.clone().into());
    capture.set_shots(app.rows.shots.clone().into());
    capture.set_log_lines(app.rows.log.model());
    capture.set_shot_folder(screenshot_dir().display().to_string().into());
    capture.set_clip_folder(clips_dir().display().to_string().into());
    let lengths: Vec<_> =
        REPLAY_LENGTHS.map(|s| Tab { text: format!("{s} s").into(), ..Tab::default() }).into();
    capture.set_lengths(Rc::new(VecModel::from(lengths)).into());
    let (recorder, note) = match app.system.backend {
        Some(b @ Backend::GpuScreenRecorder) => {
            (badge(Kind::Ok, b.name()), "60 FPS, hardware encoding (NVENC / VAAPI)")
        }
        Some(b @ Backend::WfRecorder) => {
            (badge(Kind::Ok, b.name()), "60 FPS, the first screen, with the desktop's sound")
        }
        None => (
            badge(Kind::Warn, "No recorder"),
            "Install gpu-screen-recorder or wf-recorder to enable instant replay",
        ),
    };
    capture.set_recorder(recorder);
    capture.set_recorder_note(note.into());

    capture.on_shoot(choose(Message::Shoot));
    capture.on_switch_replay({
        let dispatch = dispatch.clone();
        move |on| dispatch.send(Message::ToggleReplay(on))
    });
    capture.on_choose_length(choose(Message::SetLength));
    capture.on_save_replay(send(Message::SaveReplay));
    capture.on_dismiss_notice(send(Message::DismissNotice));
    capture.on_toggle_log(send(Message::ToggleLog));
    capture.on_clear_log(send(Message::ClearLog));
    Ok(ui)
}

impl koon_m3::App for App {
    type Message = Message;
    type Window = CaptureWindow;

    fn update(&mut self, message: Message) -> Task<Message> {
        Self::update(self, message)
    }

    fn sync(&self, ui: &CaptureWindow) {
        sync_shared(ui, &self.shared);
        let capture = ui.global::<Capture>();
        let (kind, notice) = self.notice.as_ref().map_or((Kind::Idle, ""), |(kind, text)| (*kind, text));
        capture.set_notice(notice.into());
        capture.set_notice_kind(kind.into());
        self.sync_shots(&capture);
        self.sync_replay(&capture);

        let texts = LogTexts::new(&self.log, self.log_open, self.shared.lang());
        capture.set_log(LogView {
            summary: texts.summary.into(),
            hidden_note: texts.hidden.into(),
            last_line: texts.last.into(),
            open: self.log_open,
            ..LogView::default()
        });
        let row = |text: &str, kind: Kind| LogRow { text: text.into(), kind: kind.into() };
        self.rows.log.sync(&self.log, self.log_open, row);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_i18n::Lang;
    use koon_m3::testing::Ui;

    fn ui(backend: Option<Backend>) -> Ui<App> {
        let tools = Tools { grim: true, wl_copy: false, notify_send: true };
        let system = System { tools, compositor: Compositor::Unknown, backend };
        Ui::new(App::new(Shared::plain(Lang::En), system).0, window)
    }

    fn status(active: bool, last_clip: &str) -> Message {
        let status = ReplayStatus {
            active,
            seconds: 60,
            backend: "gpu-screen-recorder".into(),
            last_clip: last_clip.into(),
        };
        Message::Status(Some(status))
    }

    #[test]
    fn only_possible_screenshots_are_offered() {
        let mut ui = ui(None);
        assert!(ui.can_click("Fullscreen"));
        assert!(ui.can_click("Region"));
        assert!(!ui.can_click("Active Window"));
        ui.assert_shows("wl-copy missing");
        ui.assert_shows("No recorder");
        let task = ui.app.update(Message::Shoot(2));
        assert!(task.window_commands().is_empty() && ui.app.shooting.is_none());

        // The window hides for the picture and asks for attention afterwards.
        let task = ui.app.update(Message::Shoot(0));
        assert_eq!(task.window_commands(), [WindowCommand::Minimize]);
        ui.sync();
        assert!(!ui.can_click("Fullscreen"));
        let shot = Shot { path: Some("/tmp/a.png".into()), copied: true, clipboard_error: None };
        let task = ui.app.update(Message::Shot(Ok(shot)));
        assert_eq!(task.window_commands(), [WindowCommand::Attention]);
        ui.sync();
        ui.assert_shows("Saved and copied to clipboard: /tmp/a.png");
        ui.assert_shows("Last screenshot");
        ui.click("Close");
        assert!(ui.app.notice.is_none());
        ui.send(Message::Shot(Ok(Shot { copied: true, ..Shot::default() })));
        ui.assert_shows("Copied to clipboard");
        ui.assert_shows("Last screenshot");
        ui.click("Close");
        ui.send(Message::Shot(Err(ShotError::Cancelled)));
        assert!(ui.app.notice.is_none(), "a cancelled selection is no error");
    }

    #[test]
    fn the_replay_buffer_is_controlled_through_the_daemon() {
        let mut ui = ui(Some(Backend::GpuScreenRecorder));
        ui.assert_shows("Daemon off");
        assert!(!ui.can_click("Save replay"));
        ui.click("Replay buffer");
        ui.assert_shows("Starting");
        ui.send(Message::ReplayDone("start", Ok(())));
        ui.send(status(true, ""));
        ui.assert_shows("Replay running");
        assert_eq!(ui.window.global::<Capture>().get_length(), 2, "the daemon's length");
        ui.click("Save replay");
        ui.assert_shows("Saving");
        ui.send(Message::ReplayDone("save", Err("no space".into())));
        ui.assert_shows("Couldn't save the replay buffer: no space");
        ui.send(status(true, "/tmp/clip.mp4"));
        ui.assert_shows("Replay saved: /tmp/clip.mp4");
        // Another length restarts the buffer.
        ui.click("15 s");
        assert_eq!((ui.app.seconds, ui.app.replay_busy), (15, Some("Starting")));
    }
}
