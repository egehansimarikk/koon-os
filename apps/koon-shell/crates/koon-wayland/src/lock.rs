//! The lock screen (`ext-session-lock-v1`).

use std::ops::Deref;
use std::rc::Rc;

use slint::{ComponentHandle, PlatformError};
use smithay_client_toolkit::session_lock;

use crate::shell::Shared;
use crate::window::SurfaceWindow;

/// The compositor's answer to a lock request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockUpdate {
    /// The session is locked: every screen is covered, and only the lock
    /// surfaces get input.
    Locked,
    /// The compositor refused the lock, because the session is locked already,
    /// or ended it. This program no longer protects the session.
    Finished,
}

/// The lock of the session. Dropping it, or the end of the program, does
/// **not** unlock the session: only [`SessionLock::unlock`] does.
#[derive(Clone)]
pub struct SessionLock {
    pub(crate) lock: session_lock::SessionLock,
    pub(crate) shared: Rc<Shared>,
}

impl SessionLock {
    /// Did the compositor confirm the lock?
    pub fn is_locked(&self) -> bool {
        self.lock.is_locked()
    }

    /// Unlocks the session. Returns when the compositor has done it, so the
    /// program may end afterwards. Does nothing unless the session is locked.
    pub fn unlock(&self) -> Result<(), PlatformError> {
        self.lock.unlock();
        let connection = &self.shared.connection;
        connection
            .roundtrip()
            .map_err(|e| format!("cannot unlock the session: {e}"))?;
        Ok(())
    }
}

/// A component on the lock surface of one screen. Dereferences to it.
///
/// Drop it when the screen is gone: one that comes back may be the same for
/// the compositor, which allows a single surface for each.
pub struct LockSurface<C: ComponentHandle> {
    pub(crate) ui: C,
    pub(crate) _window: Rc<SurfaceWindow>,
}

impl<C: ComponentHandle> LockSurface<C> {
    /// Show it right after the lock was requested: some compositors confirm
    /// the lock only when every screen has a surface.
    pub fn show(&self) -> Result<(), PlatformError> {
        self.ui.show()
    }
}

impl<C: ComponentHandle> Drop for LockSurface<C> {
    fn drop(&mut self) {
        // Slint keeps a component that is shown.
        let _ = self.ui.hide();
    }
}

impl<C: ComponentHandle> Deref for LockSurface<C> {
    type Target = C;

    fn deref(&self) -> &C {
        &self.ui
    }
}
