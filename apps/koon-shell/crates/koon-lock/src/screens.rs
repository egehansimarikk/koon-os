//! The session lock (`ext-session-lock-v1`) with a surface on every screen.
//!
//! Only [`Screens::unlock`] ends the lock, and only after the right password.
//! If anything else ends this process, the compositor keeps the session
//! locked, and the supervisor starts another one.

use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::rc::Rc;
use std::sync::OnceLock;

use koon_core::ui;
use koon_m3::{App, Dispatch, Program, Task};
use koon_wayland::{LockSurface, LockUpdate, Output, SessionLock, Shell};
use slint::PlatformError;

use crate::lock::{self, Lock, Message};
use crate::{LockWindow, readiness, supervise};

/// Where the supervisor reads what becomes of the lock.
static REPORT: OnceLock<File> = OnceLock::new();

/// Reports to `pipe` from now on.
pub fn report_to(pipe: File) {
    let _ = REPORT.set(pipe);
}

fn report(state: u8) {
    if let Some(mut pipe) = REPORT.get()
        && let Err(err) = pipe.write_all(&[state])
    {
        log::warn!("cannot report the lock state: {err}");
    }
}

/// Locks the session until the password has been given.
pub fn run() -> Result<(), String> {
    let result = Rc::new(RefCell::new(Err("the lock screen ended early".into())));
    let outcome = result.clone();
    ui::run(|shell, dispatch| Screens::open(shell, dispatch, outcome))?;
    result.replace(Ok(()))
}

struct Screens {
    shell: Shell,
    dispatch: Dispatch<Message>,
    session: SessionLock,
    windows: Vec<(Output, LockSurface<LockWindow>)>,
    lock: Lock,
    /// What [`run`] returns.
    result: Rc<RefCell<Result<(), String>>>,
}

impl Screens {
    fn open(
        shell: &Shell,
        dispatch: Dispatch<Message>,
        result: Rc<RefCell<Result<(), String>>>,
    ) -> Result<(Self, Task<Message>), PlatformError> {
        // Nobody may paste here, nor read the clipboard.
        shell.refuse_clipboard();
        let (lock, task) = Lock::new();
        let send = dispatch.clone();
        shell.on_outputs_changed(move || send.send(Message::Outputs));

        // From here on the session may be locked, even if this process ends
        // before it hears of it.
        report(supervise::REQUESTED);
        let send = dispatch.clone();
        let session = shell.lock(move |update| {
            report(match update {
                LockUpdate::Locked => {
                    readiness::set_locked(true);
                    supervise::LOCKED
                }
                LockUpdate::Finished if readiness::set_locked(false) => supervise::UNLOCKED,
                // It was never locked.
                LockUpdate::Finished => supervise::REFUSED,
            });
            send.send(Message::Session(update));
        });
        if session.is_err() {
            report(supervise::REFUSED);
        }
        let mut screens = Self {
            shell: shell.clone(),
            dispatch,
            session: session.map_err(|e| e.to_string())?,
            windows: Vec::new(),
            lock,
            result,
        };
        screens.cover()?;
        Ok((screens, task))
    }

    /// Gives every screen a window. Fails if there are screens, but none could
    /// be covered.
    fn cover(&mut self) -> Result<(), PlatformError> {
        let outputs = self.shell.outputs();
        self.windows
            .retain(|(covered, _)| outputs.iter().any(|o| o.is(covered)));
        let mut failed = None;
        for output in outputs {
            if self.windows.iter().any(|(covered, _)| output.is(covered)) {
                continue;
            }
            match self.open_window(&output) {
                Ok(window) => self.windows.push((output, window)),
                Err(err) => {
                    log::error!("cannot cover the screen {}: {err}", output.name);
                    failed = Some(err);
                }
            }
        }
        match failed {
            Some(err) if self.windows.is_empty() => Err(err),
            _ => Ok(()),
        }
    }

    fn open_window(&self, output: &Output) -> Result<LockSurface<LockWindow>, PlatformError> {
        let new = || lock::window(&self.dispatch);
        let window = self.shell.lock_surface(&self.session, output, new)?;
        self.lock.sync(&window);
        window.invoke_enter();
        window.show()?;
        Ok(window)
    }

    /// Ends the lock: the password was right.
    fn unlock(&mut self) -> Task<Message> {
        readiness::set_locked(false);
        let unlocked = self.session.unlock();
        if unlocked.is_ok() {
            report(supervise::UNLOCKED);
            log::info!("unlocked");
        }
        self.exit(unlocked.map_err(|e| e.to_string()))
    }

    fn exit(&self, result: Result<(), String>) -> Task<Message> {
        *self.result.borrow_mut() = result;
        Task::exit()
    }
}

impl Program for Screens {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::Session(LockUpdate::Finished) => {
                // Frees it as the protocol wants, if it was locked.
                let _ = self.session.unlock();
                return self.exit(Err("the compositor ended the session lock".into()));
            }
            Message::Outputs => match self.cover() {
                Ok(()) => Task::none(),
                Err(err) => return self.exit(Err(err.to_string())),
            },
            message => self.lock.update(message),
        };
        // A lock that isn't confirmed yet cannot be ended, but will be.
        if self.session.is_locked() && self.lock.take_accepted() {
            return self.unlock();
        }
        task
    }

    fn sync(&mut self) {
        for (_, window) in &self.windows {
            self.lock.sync(window);
        }
    }
}
