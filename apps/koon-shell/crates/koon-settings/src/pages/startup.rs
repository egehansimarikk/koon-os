//! Startup: apps started by the session's `autostart` script.

use koon_core::icons::symbolic;

use crate::form::{Button, Field, Form, Item};
use crate::system::SystemMessage as M;
use crate::{App, Message, strings};

pub fn form(app: &App, page: &mut Form) {
    page.card(strings::PAGE_STARTUP.get());
    page.hint(strings::STARTUP_HINT.get());
    if app.startup.is_empty() {
        page.text(strings::NO_STARTUP.get());
    }
    for (i, entry) in app.startup.iter().enumerate() {
        let named = entry.command != entry.name;
        let toggle = move |on| Message::System(M::StartupToggle(i, on));
        let remove = Some(Message::System(M::StartupRemove(i)));
        page.item(Item {
            key: entry.command.clone(),
            name: entry.name.clone(),
            detail: if named {
                entry.command.clone()
            } else {
                String::new()
            },
            switch: Some((entry.enabled, Box::new(toggle))),
            buttons: vec![Button::round(
                symbolic::TRASH,
                strings::REMOVE.get(),
                remove,
            )],
            ..Item::default()
        });
    }

    page.card(strings::STARTUP_ADD.get());
    let field = Field {
        text: app.startup_query.clone(),
        placeholder: strings::STARTUP_SEARCH.get().into(),
        icon: Some(symbolic::SEARCH),
        ..Field::default()
    };
    page.field(field, |q| Message::System(M::StartupQuery(q)));
    let mut add = |key: String, name: String, message: M| {
        page.item(Item {
            key,
            name,
            flat: true,
            buttons: vec![Button::tonal(
                strings::ADD.get(),
                Some(Message::System(message)),
            )],
            ..Item::default()
        });
    };
    for entry in app.startup_matches() {
        add(
            entry.id.clone(),
            entry.name.clone(),
            M::StartupAdd(entry.id.clone()),
        );
    }
    let query = app.startup_query.trim();
    if !query.is_empty() {
        let name = format!("{}: {query}", strings::STARTUP_COMMAND.get());
        add(String::new(), name, M::StartupAddCommand);
    }
}
