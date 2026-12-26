//! Which key does what. Pure, so that every shortcut is tested.

use slint::platform::Key;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Open,
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    NewFolder,
    CopyPath,
    SelectAll,
    ToggleHidden,
    Reload,
    EditPath,
    Filter,
    Up,
    Back,
    Forward,
    Escape,
    List,
    Grid,
    /// Moves the keyboard cursor; `true` extends the selection.
    Move(Motion, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    First,
    Last,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Modifiers {
    pub control: bool,
    pub shift: bool,
    pub alt: bool,
}

/// The command for a key, or `None` to let it pass.
///
/// `typing` means that a text field has the focus. It handles its keys itself,
/// but passes on those it has no use for, such as Delete at the end of the
/// text. Those must not reach the files.
pub fn command(text: &str, modifiers: Modifiers, typing: bool) -> Option<Command> {
    let key = text.chars().next()?;
    let command = lookup(key, modifiers)?;
    let allowed = !typing
        || matches!(
            command,
            Command::Escape
                | Command::EditPath
                | Command::Filter
                | Command::Move(Motion::Down | Motion::Up, false)
        );
    allowed.then_some(command)
}

fn lookup(key: char, Modifiers { control, shift, alt }: Modifiers) -> Option<Command> {
    let is = |k: Key| char::from(k) == key;
    // Caps Lock and Shift change the letter, not the shortcut.
    let letter = key.to_ascii_lowercase();
    Some(match (control, shift, alt) {
        (true, false, false) => match letter {
            'c' => Command::Copy,
            'x' => Command::Cut,
            'v' => Command::Paste,
            'a' => Command::SelectAll,
            'h' => Command::ToggleHidden,
            'l' => Command::EditPath,
            'f' => Command::Filter,
            'r' => Command::Reload,
            '1' => Command::List,
            '2' => Command::Grid,
            _ => return None,
        },
        (true, true, false) => match letter {
            'n' => Command::NewFolder,
            'c' => Command::CopyPath,
            _ => return None,
        },
        (false, false, true) => match () {
            () if is(Key::UpArrow) => Command::Up,
            () if is(Key::LeftArrow) => Command::Back,
            () if is(Key::RightArrow) => Command::Forward,
            () => return None,
        },
        (false, _, false) => match () {
            () if is(Key::UpArrow) => Command::Move(Motion::Up, shift),
            () if is(Key::DownArrow) => Command::Move(Motion::Down, shift),
            () if is(Key::LeftArrow) => Command::Move(Motion::Left, shift),
            () if is(Key::RightArrow) => Command::Move(Motion::Right, shift),
            () if is(Key::PageUp) => Command::Move(Motion::PageUp, shift),
            () if is(Key::PageDown) => Command::Move(Motion::PageDown, shift),
            () if is(Key::Home) => Command::Move(Motion::First, shift),
            () if is(Key::End) => Command::Move(Motion::Last, shift),
            // Shift+Delete means “delete for good” elsewhere. There is no such
            // thing here, and it must not do something else.
            () if shift => return None,
            () if is(Key::Return) => Command::Open,
            () if is(Key::F2) => Command::Rename,
            () if is(Key::F5) => Command::Reload,
            () if is(Key::Delete) => Command::Trash,
            () if is(Key::Backspace) => Command::Up,
            () if is(Key::Escape) => Command::Escape,
            () => return None,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: impl Into<char>, modifiers: &str, typing: bool) -> Option<Command> {
        let modifiers = Modifiers {
            control: modifiers.contains('c'),
            shift: modifiers.contains('s'),
            alt: modifiers.contains('a'),
        };
        command(&key.into().to_string(), modifiers, typing)
    }

    #[test]
    fn every_shortcut() {
        for (key, modifiers, command) in [
            ('c', "c", Command::Copy),
            ('x', "c", Command::Cut),
            ('v', "c", Command::Paste),
            ('V', "c", Command::Paste),
            (Key::F2.into(), "", Command::Rename),
            (Key::Delete.into(), "", Command::Trash),
            ('h', "c", Command::ToggleHidden),
            ('N', "cs", Command::NewFolder),
            ('l', "c", Command::EditPath),
            ('f', "c", Command::Filter),
            (Key::Backspace.into(), "", Command::Up),
            (Key::UpArrow.into(), "a", Command::Up),
            (Key::LeftArrow.into(), "a", Command::Back),
            (Key::RightArrow.into(), "a", Command::Forward),
            (Key::Escape.into(), "", Command::Escape),
            (Key::Return.into(), "", Command::Open),
            ('a', "c", Command::SelectAll),
            (Key::DownArrow.into(), "s", Command::Move(Motion::Down, true)),
        ] {
            assert_eq!(press(key, modifiers, false), Some(command), "{key:?} {modifiers}");
        }
        for (key, modifiers) in [('c', ""), ('n', "c"), ('c', "ca"), (Key::Delete.into(), "s")] {
            assert_eq!(press(key, modifiers, false), None, "{key:?} {modifiers}");
        }
    }

    #[test]
    fn typing_never_touches_files() {
        for (key, modifiers) in [
            (char::from(Key::Delete), ""),
            (Key::Backspace.into(), ""),
            (Key::Return.into(), ""),
            (Key::F2.into(), ""),
            ('v', "c"),
            ('x', "c"),
            ('N', "cs"),
        ] {
            assert_eq!(press(key, modifiers, true), None, "{key:?} {modifiers}");
        }
        assert_eq!(press(Key::Escape, "", true), Some(Command::Escape));
    }
}
