//! koon-notify: the Kōon notification centre.
//!
//! Owns `org.freedesktop.Notifications` on the session bus, so every
//! `notify-send`, browser, Steam… notification lands here. New notifications
//! pop up as toasts in the top-right corner (below the panel, on the
//! `Overlay` layer, at most `[notify].max_visible` at once) and are kept in a
//! history drawer that the panel's bell opens. With Do Not Disturb on, only
//! critical notifications pop up; the rest go straight to history.
//!
//! No surface exists while there is nothing to show; the popups and the drawer
//! have one each ([`koon_wayland`]).
//!
//! Toasts slide in from the right while fading in and slide out when they are
//! dismissed or expire; then the cards below close the gap. Each toast that
//! expires has one timer, so a popup that just sits there costs nothing. The
//! drawer slides out from below the panel and back before its surface goes
//! ([`Popover`], like the panel's popovers).

mod notification;
mod server;

use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use koon_core::config::{Config, NotifyConfig, NotifyPosition};
use koon_core::dbus::notify_center;
use koon_core::look::{self, Look as ShellLook};
use koon_core::pictures::{Pixels, Scalable};
use koon_core::ui::{self, Popover, present, truncate};
use koon_m3::{Dispatch, Program, Task, sync_keyed};
use koon_wayland::{
    Anchor, KeyboardInteractivity, Layer, LayerOptions, LayerWindow, Length, Margin,
};
use slint::{ComponentHandle, Image, Model, ModelRc, PlatformError, SharedString, VecModel};

use notification::{Notification, PICTURE_SIZE, Urgency};
use server::{CloseReason, ServerEvent};

slint::include_modules!();
koon_core::ui_bindings!();

/// UI strings.
mod strings {
    koon_core::texts! {
        title = "Notifications", "Bildirimler";
        empty = "No notifications", "Bildirim yok";
        clear_all = "Clear All", "Tümünü Temizle";
        dnd = "Do Not Disturb", "Rahatsız Etme";
        unnamed = "Notification", "Bildirim";
        dismiss = "Dismiss", "Kapat";
        close = "Close", "Kapat";
    }
}

/// Width of a popup and its distance from the panel and the screen's edge.
const TOAST_WIDTH: u32 = 340;
const TOAST_MARGIN: i32 = 12;
/// Like the panel's popovers.
const DRAWER_WIDTH: u32 = 380;
const DRAWER_MARGIN: i32 = 8;
/// How long a toast takes to slide out (`Theme.medium`), and the frame in
/// which it ends.
const LEAVING: Duration = Duration::from_millis(200);
const FRAME: Duration = Duration::from_millis(20);
/// More of a text is never seen.
const LONGEST: usize = 600;

fn main() -> Result<(), String> {
    koon_core::init_logging();
    ui::run(|shell, dispatch| {
        shell.refuse_clipboard();
        let (center, task) = Center::new();
        let options = Config::load().impulse;
        let toasts = LayerOptions {
            output: if options.enabled("notifications.monitor.enable")
                && !options.text("notifications.monitor.name").is_empty()
            {
                koon_wayland::OutputChoice::Named(options.text("notifications.monitor.name").into())
            } else {
                Default::default()
            },
            layer: Layer::Overlay,
            width: Length::Px(TOAST_WIDTH),
            height: Length::Content,
            ..LayerOptions::new("koon-notify")
        };
        let drawer = LayerOptions {
            layer: Layer::Overlay,
            anchor: Anchor::TOP | Anchor::RIGHT | Anchor::BOTTOM,
            width: Length::Px(DRAWER_WIDTH),
            height: Length::Fill,
            margin: Margin {
                top: DRAWER_MARGIN,
                right: DRAWER_MARGIN,
                bottom: DRAWER_MARGIN,
                left: 0,
            },
            keyboard: KeyboardInteractivity::OnDemand,
            ..LayerOptions::new("koon-notify-drawer")
        };
        let toasts = shell.layer(toasts, || toast_window(&dispatch))?;
        let drawer = shell.layer(drawer, || drawer_window(&dispatch))?;
        let send = dispatch.clone();
        drawer.on_closed(move || send.send(Message::DrawerGone));
        let windows = Windows {
            center,
            toasts,
            drawer,
        };
        Ok((windows, task))
    })
}

struct Windows {
    center: Center,
    toasts: LayerWindow<ToastWindow>,
    drawer: LayerWindow<DrawerWindow>,
}

impl Program for Windows {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.center.update(message)
    }

    fn sync(&mut self) {
        let center = &self.center;
        let position = center.config.position;
        self.toasts.update(|options| {
            let m = TOAST_MARGIN;
            let (edge, top, bottom) = match position {
                NotifyPosition::TopRight => (Anchor::TOP, m, 0),
                NotifyPosition::BottomRight => (Anchor::BOTTOM, 0, m),
            };
            options.anchor = edge | Anchor::RIGHT;
            options.margin = Margin {
                top,
                right: m,
                bottom,
                left: 0,
            };
        });
        let any = !center.toasts.is_empty();
        present(&self.toasts, any, |ui| center.sync_toasts(ui), |_| {});
        let shown = center.drawer.is_shown();
        present(&self.drawer, shown, |ui| center.sync_drawer(ui), |_| {});
    }
}

#[derive(Debug, Clone)]
enum Message {
    Look(Box<ShellLook>),
    Server(ServerEvent),
    /// A toast's time may be up.
    Expire,
    /// The toast with this key has slid out.
    Gone(i32),
    /// User closed a toast or history entry.
    Dismiss(u32),
    /// User clicked a card.
    Click(u32),
    /// User clicked the n-th button of a card.
    Act(u32, usize),
    CloseDrawer,
    /// The drawer has closed.
    DrawerGone,
    ClearAll,
    SetDnd(bool),
    Emitted(Result<(), String>),
    Saved(Result<(), String>),
    /// `org.koon.Shell.ReloadConfig` (koon-settings saved something).
    ReloadConfig,
}

/// A notification and what its card shows.
struct Entry {
    n: Notification,
    picture: Option<Scalable>,
    actions: ModelRc<SharedString>,
}

impl Entry {
    fn new(n: Notification) -> Rc<Self> {
        let actions = n.buttons().map(|(_, label)| truncate(label, 40).into());
        Rc::new(Self {
            picture: n.drawn.as_ref().map(Scalable::new),
            actions: ModelRc::new(VecModel::from_iter(actions)),
            n,
        })
    }

    /// What other programs get to see.
    fn public(&self) -> (notify_center::Note, Option<Pixels>) {
        let n = &self.n;
        let note = notify_center::Note {
            id: n.id,
            app: n.app_name.clone(),
            summary: n.summary.clone(),
            body: n.body.clone(),
            time: n.received.timestamp(),
            critical: n.urgency == Urgency::Critical,
            opens: n.has_default_action(),
            actions: n.buttons().map(|(_, label)| label.clone()).collect(),
            pictured: n.drawn.is_some(),
        };
        (note, n.drawn.clone())
    }

    fn note(&self, scale: f32) -> Note {
        let n = &self.n;
        let app = if n.app_name.is_empty() {
            strings::unnamed()
        } else {
            &n.app_name
        };
        let body = truncate(&n.body, LONGEST);
        let body: Vec<&str> = body.split_whitespace().collect();
        Note {
            id: n.id.cast_signed(),
            key: n.id.cast_signed(),
            origin: format!("{} · {}", truncate(app, 24), n.received.format("%H:%M")).into(),
            summary: truncate(&n.summary, LONGEST).into(),
            body: body.join(" ").into(),
            picture: self
                .picture
                .as_ref()
                .map_or_else(Image::default, |p| p.at(PICTURE_SIZE as f32, scale)),
            actions: self.actions.clone(),
            critical: n.urgency == Urgency::Critical,
            opens: n.has_default_action(),
            leaving: false,
        }
    }
}

/// A popup on screen.
struct Toast {
    entry: Rc<Entry>,
    key: i32,
    leaving: bool,
}

struct Center {
    config: NotifyConfig,
    look: ShellLook,
    conn: Option<zbus::Connection>,
    /// We own `org.freedesktop.Notifications` (else we are queued for it).
    owns_standard_name: bool,
    /// Newest first.
    history: Vec<Rc<Entry>>,
    /// Popups, newest first; leaving ones stay until they have slid out.
    toasts: Vec<Toast>,
    next_key: i32,
    dnd: bool,
    drawer: Popover,
}

impl Center {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load().notify;
        // The last toggle wins over the configured default.
        let dnd = koon_core::state::load_dnd().unwrap_or(config.do_not_disturb);
        server::DND.store(dnd, Ordering::Relaxed);
        let tasks = [
            Task::run(server::stream(), Message::Server),
            Task::run(look::stream(), |look| Message::Look(Box::new(look))),
            Task::run(koon_core::dbus::shell::reload_stream(), |()| {
                Message::ReloadConfig
            }),
        ];
        (Center::with(config, dnd), Task::batch(tasks))
    }

    fn with(config: NotifyConfig, dnd: bool) -> Self {
        Center {
            config,
            look: ShellLook::load(),
            conn: None,
            owns_standard_name: false,
            history: Vec::new(),
            toasts: Vec::new(),
            next_key: 0,
            dnd,
            drawer: Popover::Closed,
        }
    }

    fn timeout_of(&self, n: &Notification) -> Option<Duration> {
        n.timeout.map(|t| {
            if t.is_zero() {
                Duration::from_millis(u64::from(self.config.default_timeout_ms.max(1000)))
            } else {
                t
            }
        })
    }

    /// Wake up when toast `n` runs out. A toast that was replaced or
    /// dismissed meanwhile is simply not due yet, or gone.
    fn expire_later(&self, n: &Notification) -> Task<Message> {
        match self.timeout_of(n) {
            Some(limit) => Task::after(limit, Message::Expire),
            None => Task::none(),
        }
    }

    /// Ids of toasts that are on screen and not leaving.
    fn visible(&self) -> impl Iterator<Item = &Toast> {
        self.toasts.iter().filter(|t| !t.leaving)
    }

    /// Start the slide-out of toasts. Their cards go when it has been seen.
    fn leave(&mut self, which: impl Fn(&Notification) -> bool) -> Task<Message> {
        let mut tasks = Vec::new();
        for t in &mut self.toasts {
            if !t.leaving && which(&t.entry.n) {
                t.leaving = true;
                let time = LEAVING.mul_f32(self.look.pace) + FRAME;
                tasks.push(Task::after(time, Message::Gone(t.key)));
            }
        }
        Task::batch(tasks)
    }

    /// Older popups beyond the limit slide out.
    fn leave_surplus(&mut self) -> Task<Message> {
        let max = self.config.max_visible.max(1);
        let old: Vec<u32> = self.visible().skip(max).map(|t| t.entry.n.id).collect();
        self.leave(|n| old.contains(&n.id))
    }

    fn emit(&self, fut: impl FnOnce(zbus::Connection) -> Task<Message>) -> Task<Message> {
        match &self.conn {
            Some(conn) => fut(conn.clone()),
            None => Task::none(),
        }
    }

    fn emit_closed(&self, id: u32, reason: CloseReason) -> Task<Message> {
        self.emit(|conn| Task::perform(server::emit_closed(conn, id, reason), Message::Emitted))
    }

    /// Handle `message`, then tell D-Bus clients if the history changed.
    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        if !server::publish(self.history.iter().map(|e| e.public()).collect()) {
            return task;
        }
        let changed = self.emit(|conn| Task::perform(server::emit_history(conn), Message::Emitted));
        Task::batch([task, changed])
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Look(look) => {
                self.look = *look;
                Task::none()
            }
            Message::Server(event) => self.on_server(event),
            Message::Gone(key) => {
                self.toasts.retain(|t| t.key != key);
                Task::none()
            }
            Message::Expire => {
                let now = Instant::now();
                let expired: Vec<u32> = self
                    .visible()
                    .filter(|t| {
                        self.timeout_of(&t.entry.n)
                            .is_some_and(|limit| now.duration_since(t.entry.n.shown_at) >= limit)
                    })
                    .map(|t| t.entry.n.id)
                    .collect();
                if expired.is_empty() {
                    return Task::none();
                }
                let leave = self.leave(|n| expired.contains(&n.id));
                // Transient notifications vanish entirely once their popup ends.
                self.history
                    .retain(|e| !(e.n.transient && expired.contains(&e.n.id)));
                let mut tasks: Vec<Task<Message>> = expired
                    .into_iter()
                    .map(|id| self.emit_closed(id, CloseReason::Expired))
                    .collect();
                tasks.push(leave);
                Task::batch(tasks)
            }
            Message::Dismiss(id) => {
                let leave = self.remove(id);
                Task::batch([leave, self.emit_closed(id, CloseReason::Dismissed)])
            }
            Message::Click(id) => match self.find(id) {
                Some(n) if n.has_default_action() => self.invoke(id, "default".into()),
                Some(_) => self.handle(Message::Dismiss(id)),
                None => Task::none(),
            },
            Message::Act(id, index) => {
                let action = self.find(id).and_then(|n| n.buttons().nth(index));
                match action.map(|(key, _)| key.clone()) {
                    Some(key) => self.invoke(id, key),
                    None => Task::none(),
                }
            }
            Message::CloseDrawer => self.close_drawer(),
            Message::DrawerGone => {
                self.drawer.gone();
                Task::none()
            }
            Message::ClearAll => {
                let ids: Vec<u32> = self.history.iter().map(|e| e.n.id).collect();
                self.history.clear();
                let leave = self.leave(|_| true);
                let mut tasks: Vec<Task<Message>> = ids
                    .into_iter()
                    .map(|id| self.emit_closed(id, CloseReason::Dismissed))
                    .collect();
                tasks.push(leave);
                Task::batch(tasks)
            }
            Message::SetDnd(enabled) => {
                server::DND.store(enabled, Ordering::Relaxed);
                if enabled == self.dnd {
                    return Task::none();
                }
                self.dnd = enabled;
                log::info!("do not disturb {}", if enabled { "on" } else { "off" });
                let leave = self.leave(|n| !shows_popup(enabled, n.urgency));
                let save = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || koon_core::state::save_dnd(enabled))
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())
                    },
                    Message::Saved,
                );
                let emit = self
                    .emit(|conn| Task::perform(server::emit_dnd(conn, enabled), Message::Emitted));
                Task::batch([save, emit, leave])
            }
            Message::ReloadConfig => {
                log::info!("reloading config");
                self.config = Config::load().notify;
                self.history.truncate(self.config.history_limit.max(1));
                self.leave_surplus()
            }
            Message::Saved(result) => {
                if let Err(err) = result {
                    log::warn!(
                        "cannot save {}: {err}",
                        koon_core::state::dnd_path().display()
                    );
                }
                Task::none()
            }
            Message::Emitted(result) => {
                if let Err(err) = result {
                    log::debug!("signal emission failed: {err}");
                }
                Task::none()
            }
        }
    }

    /// Notification `id`, which a popup may show longer than the history.
    fn find(&self, id: u32) -> Option<&Notification> {
        let mut history = self.history.iter();
        let kept = history.find(|e| e.n.id == id);
        let popup = || Some(&self.toasts.iter().find(|t| t.entry.n.id == id)?.entry);
        kept.or_else(popup).map(|e| &e.n)
    }

    fn invoke(&mut self, id: u32, key: String) -> Task<Message> {
        let leave = self.remove(id);
        let action =
            self.emit(|conn| Task::perform(server::emit_action(conn, id, key), Message::Emitted));
        let closed = self.emit_closed(id, CloseReason::Dismissed);
        Task::batch([leave, action, closed])
    }

    fn on_server(&mut self, event: ServerEvent) -> Task<Message> {
        match event {
            ServerEvent::Ready(conn, primary) => {
                if primary {
                    log::info!("serving org.freedesktop.Notifications and org.koon.Notify");
                } else {
                    log::warn!(
                        "another notification daemon owns org.freedesktop.Notifications; \
                         serving org.koon.Notify and waiting to take over"
                    );
                }
                self.conn = Some(conn);
                self.owns_standard_name = primary;
                Task::none()
            }
            ServerEvent::AcquiredStandardName => {
                // The bus also announces the initial acquisition.
                if !self.owns_standard_name {
                    self.owns_standard_name = true;
                    log::info!("took over org.freedesktop.Notifications");
                }
                Task::none()
            }
            ServerEvent::Failed(err) => {
                log::error!(
                    "cannot start the notification centre ({err}); is koon-notify already running?"
                );
                // Exit cleanly so the session supervisor doesn't restart us.
                Task::exit()
            }
            ServerEvent::Notify(n) => {
                let mut n = *n;
                n.shown_at = Instant::now();
                let id = n.id;
                let popup = shows_popup(self.dnd, n.urgency);
                let expire = self.expire_later(&n);
                let entry = Entry::new(n);
                // `replaces_id`: update in place.
                self.history.retain(|old| old.n.id != id);
                self.history.insert(0, entry.clone());
                self.history.truncate(self.config.history_limit.max(1));
                let old = |t: &&mut Toast| t.entry.n.id == id && !t.leaving;
                if let Some(toast) = self.toasts.iter_mut().find(old) {
                    toast.entry = entry;
                } else if popup && !self.drawer.is_open() {
                    self.next_key = self.next_key.wrapping_add(1);
                    let key = self.next_key;
                    let leaving = false;
                    self.toasts.insert(
                        0,
                        Toast {
                            entry,
                            key,
                            leaving,
                        },
                    );
                } else {
                    return Task::none();
                }
                Task::batch([expire, self.leave_surplus()])
            }
            ServerEvent::Close(id) => {
                let known = self.history.iter().any(|e| e.n.id == id);
                let leave = self.remove(id);
                if !known {
                    return leave;
                }
                Task::batch([leave, self.emit_closed(id, CloseReason::Requested)])
            }
            ServerEvent::Dismiss(id) => self.handle(Message::Dismiss(id)),
            ServerEvent::Act(id, None) => self.handle(Message::Click(id)),
            ServerEvent::Act(id, Some(button)) => self.handle(Message::Act(id, button)),
            ServerEvent::ToggleDrawer => self.toggle_drawer(),
            ServerEvent::ClearAll => self.handle(Message::ClearAll),
            ServerEvent::SetDnd(enabled) => self.handle(Message::SetDnd(enabled)),
        }
    }

    fn remove(&mut self, id: u32) -> Task<Message> {
        self.history.retain(|e| e.n.id != id);
        self.leave(|n| n.id == id)
    }

    fn toggle_drawer(&mut self) -> Task<Message> {
        if self.drawer.is_open() {
            return self.close_drawer();
        }
        // The drawer shows everything; popups would only duplicate it.
        self.toasts.clear();
        self.drawer.open();
        Task::none()
    }

    fn close_drawer(&mut self) -> Task<Message> {
        self.drawer.close(self.look.pace, Message::DrawerGone)
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    fn sync_toasts(&self, ui: &ToastWindow) {
        apply_look(ui, &self.look);
        let bottom = self.config.position == NotifyPosition::BottomRight;
        ui.set_bottom(bottom);
        let scale = ui.window().scale_factor();
        // The newest is nearest to the edge.
        let notes = self.toasts.iter().map(|t| Note {
            key: t.key,
            leaving: t.leaving,
            ..t.entry.note(scale)
        });
        let mut notes: Vec<Note> = notes.collect();
        if bottom {
            notes.reverse();
        }
        show_notes(&ui.get_notes(), notes);
    }

    fn sync_drawer(&self, ui: &DrawerWindow) {
        apply_look(ui, &self.look);
        ui.set_open(self.drawer.is_open());
        ui.set_do_not_disturb(self.dnd);
        let scale = ui.window().scale_factor();
        let notes = self.history.iter().map(|e| e.note(scale));
        show_notes(&ui.get_notes(), notes.collect());
    }
}

/// Changes only the cards that differ, so the others keep their place.
fn show_notes(model: &ModelRc<Note>, notes: Vec<Note>) {
    if let Some(model) = model.as_any().downcast_ref::<VecModel<Note>>() {
        sync_keyed(model, notes, |n| n.key);
    }
}

fn texts<'a, W>(ui: &'a W)
where
    W: ComponentHandle,
    Strings<'a>: slint::Global<'a, W>,
{
    let text = ui.global::<Strings>();
    text.set_title(strings::title().into());
    text.set_empty(strings::empty().into());
    text.set_clear_all(strings::clear_all().into());
    text.set_do_not_disturb(strings::dnd().into());
    text.set_dismiss(strings::dismiss().into());
    text.set_close(strings::close().into());
}

fn toast_window(dispatch: &Dispatch<Message>) -> Result<ToastWindow, PlatformError> {
    let ui = ToastWindow::new()?;
    texts(&ui);
    ui.set_notes(ModelRc::new(VecModel::default()));
    let send = dispatch.clone();
    ui.on_clicked(move |id| send.send(Message::Click(id.cast_unsigned())));
    let send = dispatch.clone();
    ui.on_act(move |id, i| send.send(Message::Act(id.cast_unsigned(), i as usize)));
    let send = dispatch.clone();
    ui.on_dismiss(move |id| send.send(Message::Dismiss(id.cast_unsigned())));
    Ok(ui)
}

fn drawer_window(dispatch: &Dispatch<Message>) -> Result<DrawerWindow, PlatformError> {
    let ui = DrawerWindow::new()?;
    texts(&ui);
    ui.set_notes(ModelRc::new(VecModel::default()));
    let send = dispatch.clone();
    ui.on_clicked(move |id| send.send(Message::Click(id.cast_unsigned())));
    let send = dispatch.clone();
    ui.on_act(move |id, i| send.send(Message::Act(id.cast_unsigned(), i as usize)));
    let send = dispatch.clone();
    ui.on_dismiss(move |id| send.send(Message::Dismiss(id.cast_unsigned())));
    let send = dispatch.clone();
    ui.on_clear_all(move || send.send(Message::ClearAll));
    let send = dispatch.clone();
    ui.on_set_do_not_disturb(move |on| send.send(Message::SetDnd(on)));
    let send = dispatch.clone();
    ui.on_leave(move || send.send(Message::CloseDrawer));
    Ok(ui)
}

/// Whether a notification of `urgency` pops up as a toast: with Do Not
/// Disturb on only critical ones do (the rest still go to history).
fn shows_popup(dnd: bool, urgency: Urgency) -> bool {
    !dnd || urgency == Urgency::Critical
}

#[cfg(test)]
mod tests {
    use koon_core::pictures;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    struct Toasts(Center);

    impl App for Toasts {
        type Message = Message;
        type Window = ToastWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &ToastWindow) {
            self.0.sync_toasts(ui);
        }
    }

    struct Drawer(Center);

    impl App for Drawer {
        type Message = Message;
        type Window = DrawerWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &DrawerWindow) {
            self.0.sync_drawer(ui);
        }
    }

    fn center() -> Center {
        Center::with(NotifyConfig::default(), false)
    }

    fn toasts(center: Center) -> Ui<Toasts> {
        Ui::new(Toasts(center), |_, dispatch| toast_window(&dispatch))
    }

    fn raw(id: u32, summary: &str) -> notification::RawNotification {
        notification::RawNotification {
            id,
            app_name: "App".into(),
            app_icon: String::new(),
            summary: summary.into(),
            body: String::new(),
            actions: Vec::new(),
            hints: Default::default(),
            expire_timeout: -1,
        }
    }

    fn notify(raw: notification::RawNotification) -> Message {
        let n = Notification::from_raw(raw);
        Message::Server(ServerEvent::Notify(Box::new(n)))
    }

    /// The height that the window asks for.
    fn height(ui: &Ui<Toasts>) -> f32 {
        settle();
        ui.window.get_wanted_height()
    }

    #[test]
    fn a_toast_is_as_high_as_its_texts() {
        let mut ui = toasts(center());
        let mut toast = |body: &str, actions: &[&str]| {
            let actions = actions.iter().map(ToString::to_string).collect();
            let body = body.into();
            ui.send(notify(notification::RawNotification {
                body,
                actions,
                ..raw(1, "Summary")
            }));
            height(&ui)
        };
        let bare = toast("", &[]);
        assert_eq!(bare, 60.0, "the picture and the padding");
        let one = toast("One line", &[]);
        assert!(one > bare);
        let long = "many words ".repeat(50);
        let three = toast(&long, &[]);
        assert!(three > one && three < one + 50.0, "{three}");
        // One word that is too long for a line.
        assert!(toast(&"word".repeat(200), &[]) <= three + 1.0);
        assert_eq!(toast(&long, &["open", "Open"]), three + 40.0);
        ui.shot("toast-long", 340.0, three + 40.0);
    }

    #[test]
    fn popups_come_and_go() {
        let mut ui = toasts(center());
        for (id, summary) in [(1, "First"), (2, "Second"), (3, "Third")] {
            ui.send(notify(raw(id, summary)));
        }
        let three = height(&ui);
        ui.assert_shows("First");
        // Updated in place.
        ui.send(notify(raw(2, "Changed")));
        assert!(ui.shows("Changed") && !ui.shows("Second"));
        assert_eq!(height(&ui), three);
        // Its card stays while it slides out.
        ui.send(Message::Click(2));
        assert_eq!(height(&ui), three);
        let key = ui.app.0.toasts.iter().find(|t| t.leaving).unwrap().key;
        ui.send(Message::Gone(key));
        assert!(height(&ui) < three && !ui.shows("Changed"));
        assert_eq!(ui.app.0.history.len(), 2);
        // Only so many at a time; the rest is in the drawer.
        ui.app.0.config.max_visible = 2;
        ui.send(notify(raw(4, "Fourth")));
        let leaving = |ui: &Ui<Toasts>| {
            let toasts = ui.app.0.toasts.iter().filter(|t| t.leaving);
            toasts.map(|t| t.entry.n.id).collect::<Vec<_>>()
        };
        assert_eq!(leaving(&ui), [1]);
        ui.send(Message::ClearAll);
        assert_eq!(leaving(&ui), [4, 3, 1]);
        assert!(ui.app.0.history.is_empty());
    }

    #[test]
    fn dnd_keeps_only_critical_popups() {
        assert!(shows_popup(false, Urgency::Low));
        assert!(shows_popup(false, Urgency::Normal));
        assert!(!shows_popup(true, Urgency::Low));
        assert!(!shows_popup(true, Urgency::Normal));
        assert!(shows_popup(true, Urgency::Critical));
    }

    #[test]
    fn the_drawer_replaces_the_popups() {
        let mut center = center();
        let _ = center.update(notify(raw(1, "First")));
        assert_eq!(center.toasts.len(), 1);
        let _ = center.update(Message::Server(ServerEvent::ToggleDrawer));
        assert!(center.toasts.is_empty() && center.drawer.is_open());
        let _ = center.update(notify(raw(2, "Second")));
        assert!(center.toasts.is_empty() && center.history.len() == 2);
        // It is seen until it has closed.
        let _ = center.update(Message::CloseDrawer);
        assert!(!center.drawer.is_open() && center.drawer.is_shown());
        let _ = center.update(Message::DrawerGone);
        assert!(!center.drawer.is_shown());
        // Opened again before that, it stays.
        let _ = center.update(Message::Server(ServerEvent::ToggleDrawer));
        let _ = center.update(Message::CloseDrawer);
        let _ = center.update(Message::Server(ServerEvent::ToggleDrawer));
        let _ = center.update(Message::DrawerGone);
        assert!(center.drawer.is_open());
    }

    #[test]
    fn a_card_in_the_drawer_opens_or_goes() {
        let mut center = center();
        center.drawer.open();
        let mut ui = Ui::new(Drawer(center), |_, dispatch| drawer_window(&dispatch));
        ui.assert_shows(strings::empty());
        assert!(!ui.can_click(strings::clear_all()));
        ui.shot("drawer-empty", 380.0, 500.0);
        let actions = ["default", "Open", "reply", "Reply"];
        ui.send(notify(notification::RawNotification {
            body: "Shall we meet at noon, or is that too early for you?".into(),
            actions: actions.map(String::from).into(),
            ..raw(1, "A message")
        }));
        ui.send(notify(raw(2, "Another one")));
        let mut critical = raw(3, "The battery is almost empty");
        critical.hints.insert("urgency".into(), 2u8.into());
        ui.send(notify(critical));
        settle();
        // Only one with a default action does something when it is clicked.
        assert!(ui.press("Another one").is_empty());
        assert!(matches!(ui.press("A message")[..], [Message::Click(1)]));
        assert!(matches!(ui.press("Reply")[..], [Message::Act(1, 0)]));
        ui.click(strings::dnd());
        assert!(ui.app.0.dnd);
        ui.shot("drawer", 380.0, 700.0);
        ui.click("Reply");
        assert!(!ui.shows("A message"));
        ui.click(strings::clear_all());
        ui.assert_shows(strings::empty());
    }

    #[test]
    fn pictures_of_the_popups() {
        let mut center = center();
        center.config.max_visible = 5;
        let mut ui = toasts(center);
        ui.send(notify(notification::RawNotification {
            body: "Shall we meet at noon?".into(),
            actions: ["reply", "Reply", "later", "Remind me later"]
                .map(String::from)
                .into(),
            ..raw(1, "A message")
        }));
        let mut critical = raw(2, "The battery is almost empty");
        critical.body = "Connect the computer to power now.".into();
        critical.hints.insert("urgency".into(), 2u8.into());
        ui.send(notify(critical));
        let mut photo = Notification::from_raw(raw(3, "Screenshot saved"));
        let red = pictures::from_rgba(1, 1, vec![200, 80, 40, 255]).unwrap();
        photo.drawn = Some(pictures::rounded(&red, 72, 72, 16.0));
        ui.send(Message::Server(ServerEvent::Notify(Box::new(photo))));
        settle();
        ui.shot("toasts", 340.0, height(&ui));
    }

    #[test]
    fn other_programs_see_the_history() {
        let mut center = center();
        let _ = center.update(notify(raw(41, "One")));
        let _ = center.update(notify(raw(42, "Two")));
        let (note, picture) = center.history[0].public();
        assert_eq!((note.id, note.summary.as_str()), (42, "Two"));
        assert_eq!(note.pictured, picture.is_some());
        // As the panel's sidebar asks for it.
        let _ = center.update(Message::Server(ServerEvent::Dismiss(42)));
        assert_eq!(center.history.len(), 1);
        let _ = center.update(Message::Server(ServerEvent::Act(41, None)));
        assert!(center.history.is_empty());
    }
}
