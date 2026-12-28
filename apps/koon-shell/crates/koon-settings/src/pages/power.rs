//! Power: profile, brightness and the screen-off timeout.

use koon_core::dbus::power_profiles::PowerProfile;

use super::level_slider;
use crate::form::{Form, option};
use crate::system::{Level, SystemMessage as M};
use crate::{App, Message, RowKind, strings};

/// Screen-off timeouts offered, in minutes.
const IDLE_MINUTES: [u32; 6] = [1, 5, 10, 15, 30, 60];

pub fn form(app: &App, page: &mut Form) {
    if !app.power_loaded {
        return page.hint(strings::LOADING.get());
    }
    profiles(app, page);

    page.card(strings::BRIGHTNESS.get());
    match app.power.brightness {
        Some(percent) => {
            level_slider(page, strings::BRIGHTNESS.get(), Level::Brightness, percent);
        }
        None => page.hint(strings::NO_BACKLIGHT.get()),
    }

    idle(app, page);
}

fn profiles(app: &App, page: &mut Form) {
    page.card(strings::PROFILE.get());
    let Some(state) = &app.power.profiles else {
        return page.hint(strings::NO_PROFILES.get());
    };
    let available = PowerProfile::ALL
        .into_iter()
        .filter(|p| state.available.contains(p));
    let options = available.map(|p| {
        let title = match p {
            PowerProfile::PowerSaver => strings::PROFILE_SAVER,
            PowerProfile::Balanced => strings::PROFILE_BALANCED,
            PowerProfile::Performance => strings::PROFILE_PERFORMANCE,
        };
        let message = Message::System(M::Profile(p));
        option(title.get(), state.active == p, message).detail(p.id())
    });
    page.choose(RowKind::Tiles, "", options);
    if let Some(tuned) = state.tuned.as_deref().filter(|t| !t.is_empty()) {
        page.hint(format!("{} {tuned}", strings::PROFILE_ACTIVE.get()));
    }
}

fn idle(app: &App, page: &mut Form) {
    let current = app.power.idle;
    let mut options = IDLE_MINUTES.to_vec();
    // A value set by hand in settings.ini is shown too.
    if let Some(minutes) = current
        && !options.contains(&minutes)
    {
        options.push(minutes);
        options.sort_unstable();
    }
    let chips = options
        .into_iter()
        .map(|m| (format!("{m} {}", strings::MINUTES.get()), Some(m)))
        .chain([(strings::NEVER.get().to_string(), None)])
        .map(|(label, value)| option(label, current == value, Message::System(M::Idle(value))));
    page.card(strings::IDLE.get());
    page.hint(strings::IDLE_HINT.get());
    page.choose(RowKind::Chips, "", chips);
}
