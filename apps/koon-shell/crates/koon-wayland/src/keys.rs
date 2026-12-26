//! Keys as Slint names them.

use slint::SharedString;
use slint::platform::Key;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym, Modifiers};

/// The keys that have a name instead of a character, on the keypad too.
fn named(keysym: Keysym) -> Option<Key> {
    const FUNCTION: [Key; 24] = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
        Key::F13,
        Key::F14,
        Key::F15,
        Key::F16,
        Key::F17,
        Key::F18,
        Key::F19,
        Key::F20,
        Key::F21,
        Key::F22,
        Key::F23,
        Key::F24,
    ];
    if (Keysym::F1..=Keysym::F24).contains(&keysym) {
        return FUNCTION
            .get((keysym.raw() - Keysym::F1.raw()) as usize)
            .copied();
    }
    Some(match keysym {
        Keysym::BackSpace => Key::Backspace,
        Keysym::Tab | Keysym::KP_Tab => Key::Tab,
        Keysym::ISO_Left_Tab => Key::Backtab,
        Keysym::Return | Keysym::KP_Enter | Keysym::ISO_Enter => Key::Return,
        Keysym::Escape => Key::Escape,
        Keysym::Delete | Keysym::KP_Delete => Key::Delete,
        Keysym::Insert | Keysym::KP_Insert => Key::Insert,
        Keysym::Home | Keysym::KP_Home => Key::Home,
        Keysym::End | Keysym::KP_End => Key::End,
        Keysym::Page_Up | Keysym::KP_Page_Up => Key::PageUp,
        Keysym::Page_Down | Keysym::KP_Page_Down => Key::PageDown,
        Keysym::Up | Keysym::KP_Up => Key::UpArrow,
        Keysym::Down | Keysym::KP_Down => Key::DownArrow,
        Keysym::Left | Keysym::KP_Left => Key::LeftArrow,
        Keysym::Right | Keysym::KP_Right => Key::RightArrow,
        Keysym::Menu => Key::Menu,
        Keysym::Pause => Key::Pause,
        Keysym::Scroll_Lock => Key::ScrollLock,
        Keysym::Caps_Lock => Key::CapsLock,
        Keysym::Sys_Req | Keysym::Print => Key::SysReq,
        _ => return None,
    })
}

/// What `event` types, as the text of a Slint key event. `None` for keys that
/// type nothing: modifiers (see [`changed_modifiers`]), dead keys, media keys.
pub fn text(event: &KeyEvent, modifiers: Modifiers) -> Option<SharedString> {
    if let Some(key) = named(event.keysym) {
        return Some(key.into());
    }
    let printable = |text: &&str| !text.is_empty() && !text.chars().any(char::is_control);
    // Shortcuts need the letter; with Ctrl held, the text is a control code.
    if !modifiers.ctrl
        && let Some(text) = event.utf8.as_deref().filter(printable)
    {
        return Some(text.into());
    }
    event
        .keysym
        .key_char()
        .filter(|c| !c.is_control())
        .map(SharedString::from)
}

/// The modifier keys that went down (`true`) or up between two states. Slint
/// learns modifiers from key events, but Wayland tells them apart from keys,
/// which also covers those held before the surface had the keyboard.
pub fn changed_modifiers(old: Modifiers, new: Modifiers) -> impl Iterator<Item = (Key, bool)> {
    [
        (Key::Shift, old.shift, new.shift),
        (Key::Control, old.ctrl, new.ctrl),
        (Key::Alt, old.alt, new.alt),
        (Key::Meta, old.logo, new.logo),
    ]
    .into_iter()
    .filter(|(_, old, new)| old != new)
    .map(|(key, _, new)| (key, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(keysym: Keysym, utf8: Option<&str>) -> KeyEvent {
        KeyEvent {
            time: 0,
            raw_code: 0,
            keysym,
            utf8: utf8.map(str::to_owned),
        }
    }

    fn typed(keysym: Keysym, utf8: Option<&str>) -> Option<String> {
        text(&press(keysym, utf8), Modifiers::default()).map(Into::into)
    }

    #[test]
    fn named_keys() {
        let name = |key: Key| Some(SharedString::from(key).to_string());
        assert_eq!(typed(Keysym::Return, Some("\r")), name(Key::Return));
        assert_eq!(typed(Keysym::KP_Enter, Some("\r")), name(Key::Return));
        assert_eq!(
            typed(Keysym::BackSpace, Some("\u{8}")),
            name(Key::Backspace)
        );
        assert_eq!(typed(Keysym::ISO_Left_Tab, None), name(Key::Backtab));
        assert_eq!(typed(Keysym::F1, None), name(Key::F1));
        assert_eq!(typed(Keysym::F12, None), name(Key::F12));
        assert_eq!(typed(Keysym::KP_Left, None), name(Key::LeftArrow));
    }

    #[test]
    fn characters() {
        assert_eq!(typed(Keysym::idotless, Some("ı")).as_deref(), Some("ı"));
        assert_eq!(typed(Keysym::KP_1, Some("1")).as_deref(), Some("1"));
        assert_eq!(typed(Keysym::space, Some(" ")).as_deref(), Some(" "));
        // Compose sequences type their result with the last key.
        assert_eq!(typed(Keysym::e, Some("é")).as_deref(), Some("é"));
        for silent in [
            Keysym::Shift_L,
            Keysym::Super_L,
            Keysym::dead_acute,
            Keysym::XF86_AudioMute,
        ] {
            assert_eq!(typed(silent, None), None, "{silent:?}");
        }
    }

    #[test]
    fn shortcuts_keep_their_letter() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::default()
        };
        assert_eq!(
            text(&press(Keysym::v, Some("\u{16}")), ctrl).as_deref(),
            Some("v")
        );
    }

    #[test]
    fn modifiers_become_keys() {
        let none = Modifiers::default();
        let held = Modifiers {
            shift: true,
            logo: true,
            ..none
        };
        let keys = |a, b| {
            changed_modifiers(a, b)
                .map(|(k, d)| (SharedString::from(k), d))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(none, held),
            [(Key::Shift.into(), true), (Key::Meta.into(), true)]
        );
        assert_eq!(
            keys(held, none),
            [(Key::Shift.into(), false), (Key::Meta.into(), false)]
        );
        assert_eq!(keys(held, held), []);
    }
}
