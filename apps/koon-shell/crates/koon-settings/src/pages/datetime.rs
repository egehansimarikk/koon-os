//! Date & time: time zone, network time and the clocks.

use chrono::Local;
use koon_core::dbus::timedate::TimeDate;
use koon_core::icons::symbolic;

use crate::datetime::{ClockMessage as M, TIME_FORMAT};
use crate::form::{Button, Field, Form, Item};
use crate::{App, Kind, Message, strings};

pub fn form(app: &App, page: &mut Form) {
    let state = match &app.clock.state {
        None => return page.hint(strings::LOADING.get()),
        Some(Err(err)) => return page.error(&*strings::error(err)),
        Some(Ok(state)) => state,
    };
    page.card("");
    let time = app.config.impulse.text("time.format");
    let h24 = !time.to_lowercase().contains("ap");
    let format = if h24 {
        "%Y-%m-%d  %H:%M"
    } else {
        "%Y-%m-%d  %I:%M %p"
    };
    let now = Local::now().format(format).to_string();
    page.fact(strings::DATETIME_NOW.get(), now, true);
    // Beside what was tried, and again in the status line of the sidebar.
    if let Some(err) = &app.clock.error {
        page.error(&*strings::error(err));
    }
    network_time(app, page, state);
    zone(app, page, state);

    page.card(strings::RTC.get());
    page.toggle(strings::RTC_LOCAL.get(), state.local_rtc, |on| {
        Message::Clock(M::LocalRtc(on))
    });
    page.hint(strings::RTC_HINT.get());
}

fn network_time(app: &App, page: &mut Form, state: &TimeDate) {
    page.card(strings::SYNC_STATE.get());
    if state.can_ntp {
        page.toggle(strings::NTP.get(), state.ntp, |on| {
            Message::Clock(M::Ntp(on))
        });
        page.hint(strings::NTP_HINT.get());
    } else {
        page.hint(strings::NTP_MISSING.get());
    }
    if state.can_ntp && state.ntp {
        let badge = if state.synchronized {
            (strings::SYNCED.get(), Kind::Ok)
        } else {
            (strings::NOT_SYNCED.get(), Kind::Idle)
        };
        let label = if app.clock.syncing {
            strings::SYNCING
        } else {
            strings::SYNC_NOW
        };
        let sync = (!app.clock.busy).then_some(Message::Clock(M::Sync));
        page.item(Item {
            name: strings::SYNC_STATE.get().into(),
            icon: Some(symbolic::CLOCK),
            badge: Some(badge),
            active: state.synchronized,
            buttons: vec![Button::tonal(label.get(), sync)],
            ..Item::default()
        });
        return;
    }
    let valid = app.clock.typed_time().is_some();
    let set = (valid && !app.clock.busy).then_some(Message::Clock(M::SetTime));
    let field = Field {
        title: strings::SET_TIME.get().into(),
        detail: strings::SET_TIME_FORMAT.get(),
        text: app.clock.typed.clone(),
        placeholder: Local::now().format(TIME_FORMAT).to_string(),
        invalid: !valid,
        submit: set.clone(),
        buttons: vec![Button::filled(strings::SET.get(), set)],
        ..Field::default()
    };
    page.field(field, |t| Message::Clock(M::Typed(t)));
}

fn zone(app: &App, page: &mut Form, state: &TimeDate) {
    page.card(strings::TIMEZONE.get());
    page.item(Item {
        name: state.timezone.replace('_', " "),
        icon: Some(symbolic::CLOCK),
        text: Local::now().format("UTC%:z").to_string(),
        active: true,
        ..Item::default()
    });
    let field = Field {
        text: app.clock.query.clone(),
        placeholder: strings::TIMEZONE_SEARCH.get().into(),
        icon: Some(symbolic::SEARCH),
        ..Field::default()
    };
    page.field(field, |q| Message::Clock(M::Query(q)));
    let found = app.clock.matches();
    if found.is_empty() && !app.clock.query.trim().is_empty() {
        page.hint(strings::TIMEZONE_NONE.get());
    }
    for name in found {
        let current = name == state.timezone;
        let set = (!current && !app.clock.busy).then(|| Message::Clock(M::Zone(name.into())));
        page.item(Item {
            key: name.into(),
            name: name.replace('_', " "),
            flat: true,
            buttons: vec![Button::tonal(strings::SET.get(), set)],
            ..Item::default()
        });
    }
}
