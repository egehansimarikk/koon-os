//! A window without a display, driven by real mouse and key events.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use files_ui::{App, Config, EntryRow, MainWindow, Message, State};
use i_slint_backend_testing::{self as testing, ElementHandle};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, Model, SharedString};

pub struct Window {
    pub ui: MainWindow,
    pub app: Rc<RefCell<App>>,
    messages: Receiver<Message>,
}

#[allow(dead_code)]
impl Window {
    pub fn open(folder: &Path) -> Self {
        Self::with_config(folder, &Config::default())
    }

    pub fn with_config(folder: &Path, config: &Config) -> Self {
        testing::init_no_event_loop();
        let ui = MainWindow::new().unwrap();
        ui.window().set_size(LogicalSize::new(1080.0, 700.0));
        let (tx, messages) = mpsc::channel();
        let post = Arc::new(move |message| drop(tx.send(message)));
        let app = App::new(&ui, config, folder.to_owned(), post);
        ui.show().unwrap();
        let window = Self { ui, app, messages };
        window.settle();
        window
    }

    pub fn state(&self) -> State<'_> {
        self.ui.global::<State>()
    }

    /// Handles messages until none has come for a while.
    pub fn settle(&self) {
        while let Ok(message) = self.messages.recv_timeout(Duration::from_millis(60)) {
            // Timers run on mock time here, so “slow” folders don't occur.
            self.app.borrow_mut().update(message);
        }
        self.tick();
    }

    /// Handles messages one by one until `done`, without waiting for silence.
    pub fn pump_until(&self, what: &str, done: impl Fn() -> bool) {
        while !done() {
            let message = self.messages.recv_timeout(Duration::from_secs(10));
            self.app.borrow_mut().update(message.unwrap_or_else(|_| panic!("timed out: {what}")));
        }
    }

    /// Lets change handlers and animations run.
    pub fn tick(&self) {
        testing::mock_elapsed_time(Duration::from_millis(20));
        testing::mock_elapsed_time(Duration::from_millis(20));
    }

    pub fn wait_for(&self, what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out: {what}");
            self.settle();
        }
    }

    pub fn press(&self, key: impl Into<char>) {
        self.chord(&[], key);
    }

    pub fn chord(&self, modifiers: &[Key], key: impl Into<char>) {
        let text = SharedString::from(key.into());
        let window = self.ui.window();
        for &m in modifiers {
            window.dispatch_event(WindowEvent::KeyPressed { text: m.into() });
        }
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text });
        for &m in modifiers {
            window.dispatch_event(WindowEvent::KeyReleased { text: m.into() });
        }
        self.settle();
    }

    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            let text = SharedString::from(c);
            self.ui.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
            self.ui.window().dispatch_event(WindowEvent::KeyReleased { text });
        }
        self.settle();
    }

    pub fn find(&self, label: &str) -> Option<ElementHandle> {
        ElementHandle::find_by_accessible_label(&self.ui, label).next()
    }

    pub fn center(&self, label: &str) -> LogicalPosition {
        // A button rather than a text that happens to say the same.
        let all: Vec<_> = ElementHandle::find_by_accessible_label(&self.ui, label).collect();
        let button =
            all.iter().find(|e| e.accessible_role() == Some(testing::AccessibleRole::Button));
        let element = button.or(all.first()).unwrap_or_else(|| panic!("no element “{label}”"));
        let (at, size) = (element.absolute_position(), element.size());
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    pub fn click_at(&self, position: LogicalPosition, button: PointerEventButton) {
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        self.settle();
        // The next click is not the second half of a double click.
        testing::mock_elapsed_time(Duration::from_millis(1000));
    }

    pub fn click(&self, label: &str) {
        self.click_at(self.center(label), PointerEventButton::Left);
    }

    pub fn right_click(&self, label: &str) {
        self.click_at(self.center(label), PointerEventButton::Right);
    }

    pub fn double_click(&self, label: &str) {
        let position = self.center(label);
        let button = PointerEventButton::Left;
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        for _ in 0..2 {
            window.dispatch_event(WindowEvent::PointerPressed { position, button });
            window.dispatch_event(WindowEvent::PointerReleased { position, button });
        }
        self.settle();
    }

    pub fn rows(&self) -> Vec<EntryRow> {
        self.state().get_entries().iter().collect()
    }

    pub fn names(&self) -> Vec<String> {
        self.rows().into_iter().map(|r| r.name.into()).collect()
    }

    pub fn selected(&self) -> Vec<String> {
        self.rows().into_iter().filter(|r| r.selected).map(|r| r.name.into()).collect()
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.state().get_path().as_str())
    }
}
