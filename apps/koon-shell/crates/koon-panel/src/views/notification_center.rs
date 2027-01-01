//! The notification center of the Waffle family, which shares the state of the
//! sidebar of the other one ([`super::sidebar_right`]).

use koon_core::connect;
use koon_core::locale::{text, turkish};
use koon_core::ui::{Popover, refreshed};
use koon_m3::{Dispatch, Task};
use slint::PlatformError;

use super::{sidebar_right, waffle};
use crate::{Message, NotificationCenterWindow, Panel, apply_look};

#[derive(Debug, Clone)]
pub enum Event {
    Gone,
    /// Minutes more or less for the next lap.
    Longer(i32),
    Focus,
}

#[derive(Default)]
pub struct NotificationCenter {
    pub popover: Popover,
}

fn event(event: Event) -> Message {
    Message::View(super::Event::NotificationCenter(event))
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<NotificationCenterWindow, PlatformError> {
    let ui = NotificationCenterWindow::new()?;
    let side = |event| Message::View(super::Event::SidebarRight(event));
    use sidebar_right::Event as Side;
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_toggle_silent() => Message::DndToggle,
        on_clear() => side(Side::ClearNotes),
        on_expand(app) => side(Side::Expand(app.into())),
        on_dismiss_app(app) => side(Side::DismissApp(app.into())),
        on_unfold(id) => side(Side::Unfold(id.cast_unsigned())),
        on_opened(id) => side(Side::OpenNote(id.cast_unsigned())),
        on_acted(id, i) => side(Side::ActNote(id.cast_unsigned(), i.cast_unsigned())),
        on_dismiss_note(id) => side(Side::DismissNote(id.cast_unsigned())),
        on_turn(by) => side(Side::Month(by)),
        on_longer(by) => event(Event::Longer(by)),
        on_focus_toggle() => event(Event::Focus),
    });
    Ok(ui)
}

impl Panel {
    pub(super) fn open_notification_center(&mut self) -> Task<Message> {
        self.views.notification_center.popover.open();
        self.open_day()
    }

    pub(super) fn close_notification_center(&mut self) -> Task<Message> {
        let pace = self.look.pace;
        let popover = &mut self.views.notification_center.popover;
        let gone = popover.close_far(pace, event(Event::Gone));
        Task::batch([gone, self.close_day()])
    }

    pub(super) fn update_notification_center(&mut self, message: Event) -> Task<Message> {
        match message {
            Event::Gone => {
                self.views.notification_center.popover.gone();
                self.day_gone();
                Task::none()
            }
            Event::Longer(minutes) => {
                let seconds = self.config.impulse.number("time.pomodoro.focus");
                let seconds = (seconds as i64 + i64::from(minutes) * 60).clamp(300, 6 * 3600);
                self.save_option("time.pomodoro.focus", seconds.into())
            }
            Event::Focus if self.views.sidebar_right.timers.focus.runs() => {
                self.update_sidebar_right(sidebar_right::Event::FocusReset)
            }
            Event::Focus => {
                let start = self.update_sidebar_right(sidebar_right::Event::FocusToggle);
                Task::batch([start, self.close_view()])
            }
        }
    }

    pub fn sync_notification_center(&self, ui: &NotificationCenterWindow) {
        apply_look(ui, &self.look);
        waffle::fill(ui);
        let side = &self.views.sidebar_right;
        let options = &self.config.impulse;
        ui.set_open(self.views.notification_center.popover.is_open());
        ui.set_note_words(crate::note_words());
        ui.set_notes(side.groups.clone());
        ui.set_silent(self.center.is_some_and(|c| c.dnd));
        let date = self.now.format_localized(
            if turkish() {
                "%-d %B, %A"
            } else {
                "%A, %B %-d"
            },
            self.locale,
        );
        ui.set_date(date.to_string().into());
        let short = options.enabled("waffles.calendar.force2CharDayOfWeek");
        let (month, names, days) = self.calendar(short);
        let month = month.format_localized("%B %Y", self.locale);
        ui.set_month(month.to_string().into());
        ui.set_weekdays(refreshed(ui.get_weekdays(), names));
        ui.set_days(refreshed(ui.get_days(), days));
        ui.set_focusing(side.timers.focus.runs());
        let minutes = (options.number("time.pomodoro.focus") / 60.).round();
        ui.set_minutes(format!("{minutes} {}", text("mins", "dk")).into());
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Local, Locale, TimeZone};
    use koon_core::dbus::notify_center::Note;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::super::View;
    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = NotificationCenterWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &NotificationCenterWindow) {
            self.0.sync_notification_center(ui);
        }
    }

    #[test]
    fn notes_are_above_the_month() {
        let mut panel = crate::tests::waffle();
        panel.locale = Locale::en_US;
        panel.now = Local.with_ymd_and_hms(2026, 12, 31, 14, 30, 0).unwrap();
        let _ = panel.update_view(super::super::Event::Toggle(View::NotificationCenter));
        let mut ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        ui.sync();
        ui.window.invoke_opening();
        settle();
        ui.shot("notification-center-empty", 360., 960.);
        assert!(ui.shows("No new notifications") && ui.shows("December 2026"));
        let note = |id, app: &str, summary: &str| Note {
            id,
            app: app.into(),
            summary: summary.into(),
            body: "The second line has some more to say about it, more than fits in one.".into(),
            time: 1_790_000_000,
            actions: vec!["Reply".into()],
            ..Note::default()
        };
        let notes = vec![
            note(1, "Mail", "First"),
            note(2, "Mail", "Second"),
            note(3, "Calendar", "Meeting"),
        ];
        let side = |event| Message::View(super::super::Event::SidebarRight(event));
        ui.send(side(sidebar_right::Event::Notes(Ok(notes))));
        ui.shot("notification-center", 360., 960.);
        assert!(ui.shows("+1 notification") && !ui.shows("Second"));
        ui.click("+1 notification");
        assert!(ui.shows("Second") && ui.shows("See fewer"));
        ui.send(side(sidebar_right::Event::Unfold(1)));
        assert!(ui.shows("Reply"));
        ui.shot("notification-center-expanded", 360., 960.);
        ui.click("5 minutes more");
        assert!(ui.shows("30 mins"));
        ui.click("Focus");
        assert!(ui.app.0.views.sidebar_right.timers.focus.runs());
        assert!(!ui.app.0.views.any_is_open(), "it leaves for the work");
    }
}
