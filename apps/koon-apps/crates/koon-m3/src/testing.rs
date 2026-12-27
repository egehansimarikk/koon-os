//! Drives an [`App`] through its window on Slint's testing backend, for the
//! apps' tests (feature `testing`).

use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementRoot};
use slint::ComponentHandle;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::task::WindowCommand;
use crate::{App, Dispatch};

/// An app with its window, without an event loop: clicks become messages,
/// which are applied at once.
pub struct Ui<A: App> {
    pub app: A,
    pub window: A::Window,
    messages: UnboundedReceiver<A::Message>,
}

type WindowFn<A> = fn(&A, Dispatch<<A as App>::Message>) -> Result<<A as App>::Window, slint::PlatformError>;

impl<A: App> Ui<A>
where
    A::Message: Clone,
    A::Window: ElementRoot,
{
    pub fn new(app: A, window: WindowFn<A>) -> Self {
        koon_theme::testing::init();
        let (dispatch, messages) = Dispatch::channel();
        let window = window(&app, dispatch).expect("the window opens");
        // Tall enough that no row is scrolled out: the testing backend finds
        // only what lies inside the window.
        window.window().set_size(slint::LogicalSize::new(1100.0, 6000.0));
        app.sync(&window);
        Self { app, window, messages }
    }

    /// Applies `message` and returns what it asked of the window.
    pub fn send(&mut self, message: A::Message) -> Vec<WindowCommand> {
        let commands = self.app.update(message).window_commands();
        self.app.sync(&self.window);
        commands
    }

    /// The buttons, switches, tabs and rows labelled `label`.
    fn targets(&self, label: &str) -> Vec<ElementHandle> {
        let clickable =
            [AccessibleRole::Button, AccessibleRole::Switch, AccessibleRole::Tab, AccessibleRole::ListItem];
        ElementHandle::find_by_accessible_label(&self.window, label)
            .filter(|e| e.accessible_role().is_some_and(|r| clickable.contains(&r)))
            .collect()
    }

    /// The messages the first control labelled `label` sends; none if it is
    /// disabled. Panics if there is no such control.
    pub fn press(&mut self, label: &str) -> Vec<A::Message> {
        let targets = self.targets(label);
        let target = targets.first().unwrap_or_else(|| panic!("no {label:?} to click"));
        target.invoke_accessible_default_action();
        std::iter::from_fn(|| self.messages.try_recv().ok()).collect()
    }

    /// What the window sent outside of [`Ui::press`].
    pub fn sent(&mut self) -> Vec<A::Message> {
        std::iter::from_fn(|| self.messages.try_recv().ok()).collect()
    }

    /// Applies [`Ui::sent`].
    pub fn apply_sent(&mut self) -> Vec<WindowCommand> {
        self.sent().into_iter().flat_map(|m| self.send(m)).collect()
    }

    /// Clicks and applies what the click sent.
    pub fn click(&mut self, label: &str) -> Vec<WindowCommand> {
        let messages = self.press(label);
        messages.into_iter().flat_map(|m| self.send(m)).collect()
    }

    pub fn shows(&self, label: &str) -> bool {
        ElementHandle::find_by_accessible_label(&self.window, label).next().is_some()
    }

    /// Where the first control labelled `label` is: x, y, width and height.
    pub fn bounds(&self, label: &str) -> [f32; 4] {
        let targets = self.targets(label);
        let target = targets.first().unwrap_or_else(|| panic!("no {label:?}"));
        let (at, size) = (target.absolute_position(), target.size());
        [at.x, at.y, size.width, size.height]
    }

    /// Shows the app's state after a change made directly to it.
    pub fn sync(&self) {
        self.app.sync(&self.window);
    }

    /// Saves a picture of the window, see [`koon_theme::testing::shot`].
    pub fn shot(&self, name: &str, width: f32, height: f32) {
        koon_theme::testing::shot(&self.window, name, width, height);
    }

    #[track_caller]
    pub fn assert_shows(&self, label: &str) {
        assert!(self.shows(label), "{label:?} is not shown");
    }

    pub fn can_click(&self, label: &str) -> bool {
        self.targets(label).iter().any(|e| e.accessible_enabled() != Some(false))
    }
}
