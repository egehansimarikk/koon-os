//! koon-notify: the notifications of the Kōon desktop.
//!
//! Owns `org.freedesktop.Notifications` on the session bus, so every
//! `notify-send`, browser, Steam… notification lands here. New ones pop up in
//! a corner of the screen (beside the bar, on the `Overlay` layer), a card for
//! each app, or one for each notification in the Waffle family. All of them
//! are kept in a history that the panel lists, in the sidebar or the
//! notification center; while that is open nothing pops up beside it
//! (`HoldPopups`). With Do Not Disturb on, only critical ones pop up.
//!
//! No surface exists while there is nothing to show ([`koon_wayland`]).
//!
//! Cards slide in from the right while fading in, and out when they are
//! dismissed or expire; then the cards below close the gap. Each notification
//! that expires has one timer, so a card that just sits there costs nothing.
//! Under the pointer a card stays, and goes when the pointer does.

mod notification;
mod server;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use chrono::{Local, Locale};
use koon_core::config::{Config, NotifyPosition};
use koon_core::connect;
use koon_core::dbus::notify_center::Note;
use koon_core::look::{self, Look as ShellLook};
use koon_core::notes::{self, DISC, PHOTO};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::ui::{self, present};
use koon_m3::{Dispatch, Program, Task, sync_keyed};
use koon_wayland::{Anchor, Layer, LayerOptions, LayerWindow, Length, Margin, OutputChoice};
use slint::{ComponentHandle, Image, Model, ModelRc, PlatformError, VecModel};

use notification::{Notification, Urgency};
use server::{CloseReason, ServerEvent};

slint::include_modules!();
koon_core::ui_bindings!();
koon_core::note_bindings!();

/// Width of a card in the one family and in the other, and how far it is from
/// the edge of the screen.
const WIDTH: (u32, u32) = (390, 364);
const MARGIN: (i32, i32) = (4, 16);
/// How long a card takes to slide out (`Theme.medium`), and the frame in which
/// it ends.
const LEAVING: Duration = Duration::from_millis(200);
const FRAME: Duration = Duration::from_millis(20);
/// How often the cards that stay say anew how old they are.
const AGE: Duration = Duration::from_secs(60);

fn main() -> Result<(), String> {
    koon_core::init_logging();
    ui::run(|shell, dispatch| {
        shell.refuse_clipboard();
        let (center, task) = Center::new();
        let options = LayerOptions {
            layer: Layer::Overlay,
            height: Length::Content,
            ..LayerOptions::new("koon-notify")
        };
        let popups = shell.layer(options, || window(&dispatch))?;
        Ok((Windows { center, popups }, task))
    })
}

struct Windows {
    center: Center,
    popups: LayerWindow<PopupWindow>,
}

impl Program for Windows {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.center.update(message)
    }

    fn sync(&mut self) {
        let center = &self.center;
        self.popups.update(|options| center.place(options));
        let any = !center.popups.is_empty();
        present(&self.popups, any, |ui| center.sync_popups(ui), |_| {});
    }
}

#[derive(Debug, Clone)]
enum Message {
    Look(Box<ShellLook>),
    Server(ServerEvent),
    /// The time of a notification may be up.
    Expire,
    /// The card with this key has slid out.
    Gone(i32),
    /// The pointer came onto a card or left it.
    Hover(i32, bool),
    /// Unfold a card, or fold it.
    Toggle(i32),
    /// Dismiss everything on a card.
    DismissAll(i32),
    Dismiss(u32),
    /// The user clicked a notification.
    Click(u32),
    /// The user clicked its n-th button.
    Act(u32, usize),
    Copy(u32),
    /// The cards are a minute older.
    Aged,
    ClearAll,
    SetDnd(bool),
    Emitted(Result<(), String>),
    Saved(Result<(), String>),
    /// `org.koon.Shell.ReloadConfig` (koon-settings saved something).
    ReloadConfig,
}

/// A notification, as others get to see it and with its picture.
struct Entry {
    n: Notification,
    note: Note,
    disc: Option<Scalable>,
    photo: Option<Scalable>,
}

impl Entry {
    fn new(n: Notification) -> Rc<Self> {
        let note = Note {
            id: n.id,
            app: n.app_name.clone(),
            summary: n.summary.clone(),
            body: n.body.clone(),
            time: n.received.timestamp(),
            critical: n.urgency == Urgency::Critical,
            opens: n.has_default_action(),
            actions: n.buttons().map(|(_, label)| label.clone()).collect(),
            pictured: n.drawn.is_some(),
            photo: n.drawn.as_ref().is_some_and(|(_, photo)| *photo),
        };
        let picture = n.drawn.as_ref().and_then(|(p, photo)| {
            let bytes = p.as_bytes().to_vec();
            Some((pictures::from_rgba(p.width(), p.height(), bytes)?, *photo))
        });
        let photo = picture.as_ref().filter(|(_, photo)| *photo).map(|(p, _)| {
            let cut = pictures::rounded(p, 2 * PHOTO, 2 * PHOTO, 8.);
            Scalable::new(&cut)
        });
        let disc = picture.map(|(p, photo)| Scalable::new(&notes::disc(&p, photo, DISC)));
        Rc::new(Self {
            n,
            note,
            disc,
            photo,
        })
    }

    fn public(&self) -> (Note, Option<Pixels>) {
        let picture = self.n.drawn.as_ref().map(|(picture, _)| picture.clone());
        (self.note.clone(), picture)
    }
}

/// A card on the screen.
struct Popup {
    key: i32,
    /// Newest first, and all of the same app.
    entries: Vec<Rc<Entry>>,
    unfolded: bool,
    hovered: bool,
    leaving: bool,
    /// What is drawn, for a screen of this scale, until something changes.
    /// Cards that stay the same are not drawn again.
    drawn: RefCell<Option<(f32, NoteGroup)>>,
}

impl Popup {
    fn has(&self, id: u32) -> bool {
        self.entries.iter().any(|e| e.n.id == id)
    }

    fn changed(&mut self) {
        self.drawn = RefCell::new(None);
    }

    fn group(&self, scale: f32, waffle: bool, locale: Locale) -> NoteGroup {
        if let Some((s, group)) = &*self.drawn.borrow()
            && *s == scale
        {
            return group.clone();
        }
        let now = Local::now();
        let notes: Vec<&Note> = self.entries.iter().map(|e| &e.note).collect();
        let app = notes.first().map_or("", |n| &n.app);
        let picture = |of: fn(&Entry) -> &Option<Scalable>, size: u32| {
            let picture = self.entries.iter().find_map(|e| of(e).as_ref());
            picture.map_or_else(Image::default, |p| p.at(size as f32, scale))
        };
        let disc = picture(|e| &e.disc, DISC);
        let mut group = note_group(app, &notes, self.unfolded, &|_| false, disc, now, locale);
        if waffle && let Some(note) = notes.first() {
            let photo = picture(|e| &e.photo, PHOTO);
            // Its buttons are seen at once.
            let unfolded = self.unfolded == note.actions.is_empty();
            let line = note_line(note, unfolded, photo, now, locale);
            group.lines = [line].as_slice().into();
        }
        group.key = self.key;
        group.leaving = self.leaving;
        *self.drawn.borrow_mut() = Some((scale, group.clone()));
        group
    }
}

struct Center {
    config: Config,
    locale: Locale,
    look: ShellLook,
    conn: Option<zbus::Connection>,
    /// We own `org.freedesktop.Notifications` (else we are queued for it).
    owns_standard_name: bool,
    /// Newest first.
    history: Vec<Rc<Entry>>,
    /// Newest first; leaving ones stay until they have slid out.
    popups: Vec<Popup>,
    next_key: i32,
    dnd: bool,
    /// The list of them is open.
    held: bool,
    /// [`Message::Aged`] is on its way.
    aging: bool,
}

impl Center {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load();
        koon_core::locale::set_language(config.impulse.text("language.ui"));
        // The last toggle wins over the configured default.
        let dnd = koon_core::state::load_dnd().unwrap_or(config.notify.do_not_disturb);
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

    fn with(config: Config, dnd: bool) -> Self {
        Center {
            config,
            locale: koon_core::locale::system_locale(),
            look: ShellLook::load(),
            conn: None,
            owns_standard_name: false,
            history: Vec::new(),
            popups: Vec::new(),
            next_key: 0,
            dnd,
            held: false,
            aging: false,
        }
    }

    fn waffle(&self) -> bool {
        self.config.impulse.waffle()
    }

    fn timeout_of(&self, n: &Notification) -> Option<Duration> {
        let usual = self.config.impulse.number("notifications.timeout");
        let usual = Duration::from_millis(usual.clamp(100., 600_000.) as u64);
        n.timeout.map(|t| if t.is_zero() { usual } else { t })
    }

    /// Wake up when the time of `n` is up. One that was replaced or dismissed
    /// meanwhile is simply not due yet, or gone.
    fn expire_later(&self, n: &Notification) -> Task<Message> {
        match self.timeout_of(n) {
            Some(limit) => Task::after(limit, Message::Expire),
            None => Task::none(),
        }
    }

    /// Takes notifications off the cards. A card with nothing left slides out
    /// and goes when that has been seen.
    fn leave(&mut self, which: impl Fn(&Notification) -> bool) -> Task<Message> {
        let mut tasks = Vec::new();
        for popup in self.popups.iter_mut().filter(|p| !p.leaving) {
            if popup.entries.iter().all(|e| which(&e.n)) {
                popup.leaving = true;
                let time = LEAVING.mul_f32(self.look.pace) + FRAME;
                tasks.push(Task::after(time, Message::Gone(popup.key)));
            } else {
                popup.entries.retain(|e| !which(&e.n));
            }
            popup.changed();
        }
        Task::batch(tasks)
    }

    /// Older cards beyond the limit slide out.
    fn leave_surplus(&mut self) -> Task<Message> {
        let max = self.config.notify.max_visible.max(1);
        let old = self.popups.iter().filter(|p| !p.leaving).skip(max);
        let old: Vec<u32> = old.flat_map(|p| p.entries.iter().map(|e| e.n.id)).collect();
        if old.is_empty() {
            return Task::none();
        }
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
        let mut task = self.handle(message);
        if !self.aging && !self.popups.is_empty() {
            self.aging = true;
            task = Task::batch([task, Task::after(AGE, Message::Aged)]);
        }
        if !server::publish(self.history.iter().map(|e| e.public()).collect()) {
            return task;
        }
        let changed = self.emit(|conn| Task::perform(server::emit_history(conn), Message::Emitted));
        Task::batch([task, changed])
    }

    /// The time of these is up.
    fn expire(&mut self, ids: &[u32]) -> Task<Message> {
        if ids.is_empty() {
            return Task::none();
        }
        let leave = self.leave(|n| ids.contains(&n.id));
        // Transient notifications vanish entirely once their popup ends.
        self.history
            .retain(|e| !(e.n.transient && ids.contains(&e.n.id)));
        let closed = ids
            .iter()
            .map(|id| self.emit_closed(*id, CloseReason::Expired));
        Task::batch(closed.chain([leave]).collect::<Vec<_>>())
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Look(look) => {
                self.look = *look;
                Task::none()
            }
            Message::Server(event) => self.on_server(event),
            Message::Gone(key) => {
                self.popups.retain(|p| p.key != key);
                Task::none()
            }
            Message::Aged => {
                self.aging = false;
                self.popups.iter_mut().for_each(Popup::changed);
                Task::none()
            }
            Message::Expire => {
                let now = Instant::now();
                let due = |e: &&Rc<Entry>| {
                    let limit = self.timeout_of(&e.n);
                    limit.is_some_and(|limit| now.duration_since(e.n.shown_at) >= limit)
                };
                let shown = self.popups.iter().filter(|p| !p.leaving && !p.hovered);
                let due = shown.flat_map(|p| p.entries.iter().filter(due));
                let due: Vec<u32> = due.map(|e| e.n.id).collect();
                self.expire(&due)
            }
            Message::Hover(key, on) => {
                let Some(popup) = self.popups.iter_mut().find(|p| p.key == key) else {
                    return Task::none();
                };
                let left = popup.hovered && !on && !popup.leaving;
                popup.hovered = on;
                if !left {
                    return Task::none();
                }
                let seen = popup.entries.iter().filter(|e| e.n.timeout.is_some());
                let seen: Vec<u32> = seen.map(|e| e.n.id).collect();
                self.expire(&seen)
            }
            Message::Toggle(key) => {
                if let Some(popup) = self.popups.iter_mut().find(|p| p.key == key) {
                    popup.unfolded = !popup.unfolded;
                    popup.changed();
                }
                Task::none()
            }
            Message::DismissAll(key) => {
                let Some(popup) = self.popups.iter().find(|p| p.key == key) else {
                    return Task::none();
                };
                let ids: Vec<u32> = popup.entries.iter().map(|e| e.n.id).collect();
                let all = ids.into_iter().map(|id| self.handle(Message::Dismiss(id)));
                Task::batch(all.collect::<Vec<_>>())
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
            Message::Copy(id) => {
                let Some(n) = self.find(id) else {
                    return Task::none();
                };
                let text = if n.body.is_empty() {
                    &n.summary
                } else {
                    &n.body
                };
                let text = text.clone();
                let copy = move || koon_core::launch::copy_to_clipboard(&text);
                let copy = async move {
                    let copied = tokio::task::spawn_blocking(copy).await;
                    copied
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())
                };
                Task::perform(copy, Message::Emitted)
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
                let waffle = self.waffle();
                self.config = Config::load();
                koon_core::locale::set_language(self.config.impulse.text("language.ui"));
                self.history
                    .truncate(self.config.notify.history_limit.max(1));
                self.popups.iter_mut().for_each(Popup::changed);
                if waffle != self.waffle() {
                    // Their cards are not made alike. The history has them.
                    self.popups.clear();
                }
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

    /// Notification `id`, which a card may show longer than the history.
    fn find(&self, id: u32) -> Option<&Notification> {
        let mut history = self.history.iter();
        let kept = history.find(|e| e.n.id == id);
        let popup = || {
            let mut shown = self.popups.iter().flat_map(|p| &p.entries);
            shown.find(|e| e.n.id == id)
        };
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
                let pops_up = shows_popup(self.dnd, n.urgency) && !self.held;
                let expire = self.expire_later(&n);
                let entry = Entry::new(n);
                // `replaces_id`: update in place.
                self.history.retain(|old| old.n.id != id);
                self.history.insert(0, entry.clone());
                self.history
                    .truncate(self.config.notify.history_limit.max(1));
                if !self.pop_up(entry, pops_up) {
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
            ServerEvent::Hold(hold) => {
                self.held = hold;
                // The list has them.
                if hold {
                    self.leave(|_| true)
                } else {
                    Task::none()
                }
            }
            ServerEvent::ClearAll => self.handle(Message::ClearAll),
            ServerEvent::SetDnd(enabled) => self.handle(Message::SetDnd(enabled)),
        }
    }

    /// Shows a notification: where it was, on the card of its app, or, if
    /// `new` ones are to pop up, on one of its own.
    fn pop_up(&mut self, entry: Rc<Entry>, new: bool) -> bool {
        let waffle = self.waffle();
        let mut shown = self.popups.iter_mut().filter(|p| !p.leaving);
        if let Some(popup) = shown.find(|p| p.has(entry.n.id)) {
            let old = popup.entries.iter_mut().find(|e| e.n.id == entry.n.id);
            if let Some(old) = old {
                *old = entry;
            }
            popup.changed();
            return true;
        }
        if !new {
            return false;
        }
        let same = |p: &&mut Popup| p.entries[0].n.app_name == entry.n.app_name;
        let mut shown = self.popups.iter_mut().filter(|p| !p.leaving && !waffle);
        if let Some(popup) = shown.find(same) {
            popup.entries.insert(0, entry);
            popup.changed();
            return true;
        }
        self.next_key = self.next_key.wrapping_add(1);
        let popup = Popup {
            key: self.next_key,
            entries: vec![entry],
            unfolded: false,
            hovered: false,
            leaving: false,
            drawn: RefCell::new(None),
        };
        self.popups.insert(0, popup);
        true
    }

    fn remove(&mut self, id: u32) -> Task<Message> {
        self.history.retain(|e| e.n.id != id);
        if self.popups.iter().any(|p| p.has(id)) {
            self.leave(|n| n.id == id)
        } else {
            Task::none()
        }
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    fn at_bottom(&self) -> bool {
        self.config.notify.position == NotifyPosition::BottomRight
    }

    fn place(&self, options: &mut LayerOptions) {
        let o = &self.config.impulse;
        let (width, margin) = if self.waffle() {
            (WIDTH.1, MARGIN.1)
        } else {
            (WIDTH.0, MARGIN.0)
        };
        let screen = o.text("notifications.monitor.name");
        options.output = if o.enabled("notifications.monitor.enable") && !screen.is_empty() {
            OutputChoice::Named(screen.into())
        } else {
            OutputChoice::default()
        };
        options.width = Length::Px(width);
        let (edge, top, bottom) = if self.at_bottom() {
            (Anchor::BOTTOM, 0, margin)
        } else {
            (Anchor::TOP, margin, 0)
        };
        options.anchor = edge | Anchor::RIGHT;
        options.margin = Margin {
            top,
            right: margin,
            bottom,
            left: 0,
        };
    }

    fn sync_popups(&self, ui: &PopupWindow) {
        apply_look(ui, &self.look);
        ui.set_words(note_words());
        let bottom = self.at_bottom();
        ui.set_bottom(bottom);
        let scale = ui.window().scale_factor();
        // The newest is nearest to the edge.
        let groups = self.popups.iter();
        let groups = groups.map(|p| p.group(scale, self.waffle(), self.locale));
        let mut groups: Vec<NoteGroup> = groups.collect();
        if bottom {
            groups.reverse();
        }
        // Changes only the cards that differ, so the others keep their place.
        let model = ui.get_groups();
        if let Some(model) = model.as_any().downcast_ref::<VecModel<NoteGroup>>() {
            sync_keyed(model, groups, |g| g.key);
        }
    }
}

fn window(dispatch: &Dispatch<Message>) -> Result<PopupWindow, PlatformError> {
    let ui = PopupWindow::new()?;
    ui.set_groups(ModelRc::new(VecModel::default()));
    connect!(ui, dispatch, {
        on_toggled(key) => Message::Toggle(key),
        on_dismissed(key) => Message::DismissAll(key),
        on_hovered(key, on) => Message::Hover(key, on),
        on_opened(id) => Message::Click(id.cast_unsigned()),
        on_acted(id, i) => Message::Act(id.cast_unsigned(), i as usize),
        on_dismissed_one(id) => Message::Dismiss(id.cast_unsigned()),
        on_copied(id) => Message::Copy(id.cast_unsigned()),
    });
    Ok(ui)
}

/// Whether a notification of `urgency` pops up: with Do Not Disturb on only
/// critical ones do (the rest still go to history).
fn shows_popup(dnd: bool, urgency: Urgency) -> bool {
    !dnd || urgency == Urgency::Critical
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    struct Popups(Center);

    impl App for Popups {
        type Message = Message;
        type Window = PopupWindow;

        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }

        fn sync(&self, ui: &PopupWindow) {
            self.0.sync_popups(ui);
        }
    }

    fn center(family: &str) -> Center {
        koon_core::locale::set_language("en");
        let mut config = Config::default();
        config.impulse = config.impulse.with("panelFamily", family.into());
        let look = ShellLook::new(&config, &koon_theme::ThemeFile::default(), false);
        Center {
            look,
            ..Center::with(config, false)
        }
    }

    fn popups(center: Center) -> Ui<Popups> {
        Ui::new(Popups(center), |_, dispatch| window(&dispatch))
    }

    fn raw(id: u32, app: &str, summary: &str) -> notification::RawNotification {
        notification::RawNotification {
            id,
            app_name: app.into(),
            app_icon: String::new(),
            summary: summary.into(),
            body: "Shall we meet at noon, or is that too early for you?".into(),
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
    fn height(ui: &Ui<Popups>) -> f32 {
        settle();
        ui.window.get_wanted_height()
    }

    fn cards(ui: &Ui<Popups>) -> Vec<Vec<u32>> {
        let shown = ui.app.0.popups.iter().filter(|p| !p.leaving);
        shown
            .map(|p| p.entries.iter().map(|e| e.n.id).collect())
            .collect()
    }

    #[test]
    fn an_app_has_one_card() {
        let mut ui = popups(center("ii"));
        ui.send(notify(raw(1, "Mail", "First")));
        ui.send(notify(raw(2, "Chat", "Second")));
        let two = height(&ui);
        ui.send(notify(raw(3, "Mail", "Third")));
        ui.send(notify(raw(4, "Mail", "Fourth")));
        assert_eq!(cards(&ui), [vec![2], vec![4, 3, 1]]);
        let folded = height(&ui);
        assert!(folded > two, "a second line");
        ui.shot("popups", 390., folded);
        // Updated in place.
        ui.send(notify(raw(3, "Mail", "Changed")));
        assert_eq!(cards(&ui)[1], [4, 3, 1]);
        let key = ui.app.0.popups[1].key;
        ui.send(Message::Toggle(key));
        assert!(height(&ui) > folded);
        ui.shot("popups-unfolded", 390., height(&ui));
        // One goes, then the whole card, which stays while it slides out.
        ui.send(Message::Dismiss(3));
        assert_eq!(cards(&ui)[1], [4, 1]);
        ui.send(Message::DismissAll(key));
        assert_eq!(cards(&ui), [vec![2]]);
        assert_eq!(ui.app.0.popups.len(), 2);
        ui.send(Message::Gone(key));
        assert_eq!(ui.app.0.popups.len(), 1);
        assert_eq!(ui.app.0.history.len(), 1);
    }

    #[test]
    fn only_so_many_cards_at_a_time() {
        let mut center = center("ii");
        center.config.notify.max_visible = 2;
        let mut ui = popups(center);
        for (id, app) in [(1, "A"), (2, "B"), (3, "C")] {
            ui.send(notify(raw(id, app, "Text")));
        }
        assert_eq!(cards(&ui), [vec![3], vec![2]]);
        assert_eq!(ui.app.0.history.len(), 3);
        ui.send(Message::ClearAll);
        assert!(cards(&ui).is_empty() && ui.app.0.history.is_empty());
    }

    #[test]
    fn a_card_under_the_pointer_stays() {
        let mut ui = popups(center("ii"));
        let options = &ui.app.0.config.impulse;
        ui.app.0.config.impulse = options.with("notifications.timeout", 100.into());
        ui.send(notify(raw(1, "Mail", "First")));
        let mut critical = raw(2, "Mail", "Second");
        critical.hints.insert("urgency".into(), 2u8.into());
        ui.send(notify(critical));
        let key = ui.app.0.popups[0].key;
        ui.send(Message::Hover(key, true));
        std::thread::sleep(Duration::from_millis(120));
        ui.send(Message::Expire);
        assert_eq!(cards(&ui), [[2, 1]]);
        ui.send(Message::Hover(key, false));
        assert_eq!(cards(&ui), [[2]], "a critical one waits for an answer");
        ui.send(notify(raw(3, "Mail", "Third")));
        std::thread::sleep(Duration::from_millis(120));
        ui.send(Message::Expire);
        assert_eq!(cards(&ui), [[2]]);
        assert_eq!(ui.app.0.history.len(), 3);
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
    fn nothing_pops_up_beside_the_list() {
        let mut ui = popups(center("ii"));
        ui.send(notify(raw(1, "Mail", "First")));
        ui.send(Message::Server(ServerEvent::Hold(true)));
        ui.send(notify(raw(2, "Mail", "Second")));
        assert!(cards(&ui).is_empty());
        assert_eq!(ui.app.0.history.len(), 2);
        ui.send(Message::Server(ServerEvent::Hold(false)));
        ui.send(notify(raw(3, "Mail", "Third")));
        assert_eq!(cards(&ui), [[3]]);
    }

    #[test]
    fn a_waffle_card_has_one_notification() {
        let mut ui = popups(center("waffle"));
        ui.send(notify(raw(1, "Mail", "First")));
        let mut asks = raw(2, "Mail", "A question");
        asks.actions = ["default", "Open", "yes", "Yes", "no", "No"]
            .map(String::from)
            .into();
        ui.send(notify(asks));
        let mut photo = Notification::from_raw(raw(3, "Camera", "Screenshot saved"));
        let red = [200, 80, 40, 255].repeat(96 * 96);
        let red = pictures::from_rgba(96, 96, red).unwrap();
        photo.drawn = Some((pictures::cover(&red, 96, 96), true));
        ui.send(Message::Server(ServerEvent::Notify(Box::new(photo))));
        assert_eq!(cards(&ui), [[3], [2], [1]]);
        let height = height(&ui);
        ui.shot("popups-waffle", 364., height);
        assert!(matches!(ui.press("Yes")[..], [Message::Act(2, 0)]));
    }

    #[test]
    fn other_programs_see_the_history() {
        let mut center = center("ii");
        let _ = center.update(notify(raw(41, "App", "One")));
        let _ = center.update(notify(raw(42, "App", "Two")));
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
