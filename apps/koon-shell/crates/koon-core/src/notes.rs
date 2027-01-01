//! What notifications look like, wherever they are shown: as they pop up
//! (`koon-notify`) and in the lists of the panel. `ui/notes.slint` has the
//! cards, [`note_bindings!`](crate::note_bindings) fills them.

use chrono::{DateTime, Local, Locale};

use crate::dbus::notify_center::Note;
use crate::locale::text;
use crate::pictures::{self, DynamicImage, Pixels};

/// More of a text is never seen.
pub const LONGEST: usize = 600;
/// Of the picture in front of a group, and of one beside a text, in logical
/// pixels.
pub const DISC: u32 = 38;
pub const PHOTO: u32 = 48;

/// How long ago, in as few letters as it takes.
pub fn ago(time: i64, now: DateTime<Local>, locale: Locale) -> String {
    let Some(then) = DateTime::from_timestamp(time, 0).map(|t| t.with_timezone(&Local)) else {
        return String::new();
    };
    let minutes = (now - then).num_minutes();
    let days = (now.date_naive() - then.date_naive()).num_days();
    match () {
        () if minutes < 1 => text("Now", "Şimdi").into(),
        () if minutes < 60 => format!("{minutes}{}", text("m", " dk")),
        () if days < 1 => format!("{}{}", minutes / 60, text("h", " sa")),
        () if days == 1 => text("Yesterday", "Dün").into(),
        () => then.format_localized("%e %b", locale).to_string(),
    }
}

/// The notifications of each app. The one that was heard of last comes first.
pub fn by_app(notes: &[Note]) -> Vec<(&str, Vec<&Note>)> {
    let mut apps: Vec<(&str, Vec<&Note>)> = Vec::new();
    for note in notes {
        match apps.iter_mut().find(|(app, _)| *app == note.app) {
            Some((_, of_app)) => of_app.push(note),
            None => apps.push((&note.app, vec![note])),
        }
    }
    apps
}

/// The picture of a notification in `size` logical pixels: a disc of a photo,
/// or the whole icon.
pub fn disc(picture: &DynamicImage, photo: bool, size: u32) -> Pixels {
    let size = 2 * size;
    if photo {
        pictures::rounded(picture, size, size, size as f32 / 2.)
    } else {
        pictures::square(picture, size)
    }
}

/// Defines `note_line`, `note_group` and `note_words`. The root file must
/// export what is in `notes.slint`.
#[macro_export]
macro_rules! note_bindings {
    () => {
        pub fn note_line(
            note: &$crate::dbus::notify_center::Note,
            unfolded: bool,
            photo: slint::Image,
            now: chrono::DateTime<chrono::Local>,
            locale: chrono::Locale,
        ) -> NoteLine {
            use $crate::notes::{LONGEST, ago};
            use $crate::ui::truncate;
            let actions: Vec<slint::SharedString> = note
                .actions
                .iter()
                .map(|a| truncate(a, 40).into())
                .collect();
            NoteLine {
                id: note.id.cast_signed(),
                summary: truncate(&note.summary, LONGEST).into(),
                body: truncate(&note.body, LONGEST).into(),
                time: ago(note.time, now, locale).into(),
                actions: actions.as_slice().into(),
                unfolded,
                photo,
            }
        }

        /// `notes` of one app, newest first; all of them if it is `expanded`.
        /// `unfolded` tells which show all of their text.
        pub fn note_group(
            app: &str,
            notes: &[&$crate::dbus::notify_center::Note],
            expanded: bool,
            unfolded: &dyn Fn(u32) -> bool,
            picture: slint::Image,
            now: chrono::DateTime<chrono::Local>,
            locale: chrono::Locale,
        ) -> NoteGroup {
            let name = if app.is_empty() {
                $crate::locale::text("Notification", "Bildirim")
            } else {
                app
            };
            let shown = if expanded { notes.len() } else { 2 };
            let line = |n: &&$crate::dbus::notify_center::Note| {
                note_line(n, unfolded(n.id), slint::Image::default(), now, locale)
            };
            let lines: Vec<NoteLine> = notes.iter().take(shown).map(line).collect();
            let newest = notes.first();
            NoteGroup {
                key: 0,
                app: app.into(),
                heading: match newest {
                    Some(note) if notes.len() == 1 && !note.summary.is_empty() => {
                        $crate::ui::truncate(&note.summary, $crate::notes::LONGEST).into()
                    }
                    _ => name.into(),
                },
                time: newest
                    .map(|n| $crate::notes::ago(n.time, now, locale))
                    .unwrap_or_default()
                    .into(),
                count: notes.len() as i32,
                picture,
                critical: notes.iter().any(|n| n.critical),
                expanded,
                leaving: false,
                lines: lines.as_slice().into(),
            }
        }

        pub fn note_words() -> NoteWords {
            use $crate::locale::text;
            NoteWords {
                expand: text("Expand", "Genişlet").into(),
                dismiss: text("Close", "Kapat").into(),
                copy: text("Copy", "Kopyala").into(),
                fewer: text("See fewer", "Daha az göster").into(),
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn the_time_is_short() {
        crate::locale::set_language("en");
        let now = Local.with_ymd_and_hms(2026, 12, 31, 14, 30, 0).unwrap();
        let before = |seconds: i64| ago(now.timestamp() - seconds, now, Locale::en_US);
        assert_eq!(before(20), "Now");
        assert_eq!(before(5 * 60), "5m");
        assert_eq!(before(3 * 3600), "3h");
        assert_eq!(before(24 * 3600), "Yesterday");
        assert_eq!(before(6 * 24 * 3600), "25 Dec");
    }

    #[test]
    fn apps_are_in_the_order_of_their_newest() {
        let note = |id, app: &str| Note {
            id,
            app: app.into(),
            ..Note::default()
        };
        let notes = [note(3, "Mail"), note(2, "Chat"), note(1, "Mail")];
        let apps = by_app(&notes);
        assert_eq!(apps.len(), 2);
        assert_eq!((apps[0].0, apps[0].1.len()), ("Mail", 2));
        assert_eq!(apps[1].1[0].id, 2);
    }
}
