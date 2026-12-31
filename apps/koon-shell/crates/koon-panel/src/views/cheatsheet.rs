//! The shortcuts that Hyprland has now, in groups, and the periodic table.
//!
//! `hyprland.conf` describes each shortcut as `Group: What it does`. One that
//! has no description is not shown.

use koon_core::connect;
use koon_core::hyprland::ipc::{self, Bind};
use koon_core::impulse::Options;
use koon_core::locale::text;
use koon_core::ui::refreshed;
use koon_m3::{Dispatch, Task};
use slint::{ModelRc, PlatformError, SharedString, VecModel};

use crate::{
    CheatsheetWindow, Element, Message, Panel, Shortcut, ShortcutColumn, ShortcutGroup, apply_look,
};

/// Row, column, number, symbol, name and weight of each element.
const ELEMENTS: &str = include_str!("../elements.tsv");

#[derive(Debug, Clone)]
pub enum Event {
    Loaded(Vec<Bind>, f64),
}

#[derive(Default)]
pub struct Cheatsheet {
    columns: ModelRc<ShortcutColumn>,
    elements: Option<ModelRc<Element>>,
}

#[derive(Debug, Clone, PartialEq)]
struct Group {
    name: String,
    lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq)]
struct Line {
    held: Vec<&'static str>,
    key: String,
    text: String,
}

impl Cheatsheet {
    pub fn close(&mut self) {
        *self = Self {
            elements: self.elements.take(),
            ..Self::default()
        };
    }

    pub fn update(&mut self, event: Event, opts: &Options) {
        let Event::Loaded(binds, height) = event;
        self.columns = shown(&groups(&binds), height, opts);
    }
}

/// The columns for a screen of this height.
fn shown(groups: &[Group], height: f64, opts: &Options) -> ModelRc<ShortcutColumn> {
    let split = opts.enabled("cheatsheet.splitButtons");
    let shortcut = |line: &Line, widest: &mut usize| {
        let names = line.held.iter().map(|k| key_name(k, opts));
        let held: Vec<SharedString> = if split {
            names.map(Into::into).collect()
        } else if line.held.is_empty() {
            Vec::new()
        } else {
            vec![names.collect::<Vec<_>>().join(" ").into()]
        };
        let key = key_name(&line.key, opts);
        // The edges of a key are about as wide as two letters.
        let wide: usize = held.iter().map(|k| k.chars().count() + 3).sum();
        *widest = (*widest).max(wide + key.chars().count() + 5);
        let text = line.text.replace("<Number>", "…");
        Shortcut {
            held: model(held),
            key: key.into(),
            text: text.replace("<Direction>", "…").into(),
        }
    };
    let line = font_size(opts, "key") + 14. + 7.;
    let room = (height * 0.7 - 8.).max(240.);
    let columns = columns(groups, room, line).into_iter().map(|groups| {
        let mut widest = 0;
        let groups = groups.into_iter().map(|group| {
            let lines = group.lines.iter().map(|line| shortcut(line, &mut widest));
            ShortcutGroup {
                title: heading(&group.name),
                lines: model(lines.collect::<Vec<_>>()),
            }
        });
        let groups = model(groups.collect::<Vec<_>>());
        ShortcutColumn {
            groups,
            letters: widest as i32,
        }
    });
    model(columns.collect::<Vec<_>>())
}

fn font_size(opts: &Options, of: &str) -> f64 {
    let size = opts.number(&format!("cheatsheet.fontSize.{of}"));
    size.clamp(8., 26.)
}

const ORDER: [&str; 8] = [
    "Shell",
    "App",
    "Window",
    "Workspace",
    "Utilities",
    "Media",
    "Screen",
    "Session",
];

fn held(mask: u32) -> Vec<&'static str> {
    [(2, "Ctrl"), (6, "Super"), (0, "Shift"), (3, "Alt")]
        .into_iter()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, name)| name)
        .collect()
}

/// Of ten shortcuts that differ only in a number, or four in a direction, the
/// first one stands for all.
fn groups(binds: &[Bind]) -> Vec<Group> {
    let mut found: Vec<Group> = Vec::new();
    for bind in binds {
        let Some((name, text)) = bind.description.split_once(": ") else {
            continue;
        };
        let lower = bind.key.to_lowercase();
        let digit = bind.key.len() == 1 && bind.key.bytes().all(|b| b.is_ascii_digit());
        if (digit && bind.key != "1") || matches!(lower.as_str(), "right" | "up" | "down") {
            continue;
        }
        let mut line = Line {
            held: held(bind.modmask),
            key: bind.key.clone(),
            text: text.to_owned(),
        };
        if digit {
            line.key = "<Number>".into();
            line.text = text.replace('1', "<Number>");
        } else if lower == "left" {
            line.key = "<Direction>".into();
            let mut words: Vec<&str> = text.split(' ').collect();
            if words.last().is_some_and(|w| w.eq_ignore_ascii_case("left")) {
                words.pop();
                words.push("<Direction>");
            }
            line.text = words.join(" ");
        }
        // A key that is held already is not pressed once more.
        if lower.starts_with("super_") {
            line.key.clear();
            if line.held.is_empty() {
                line.held.push("Super");
            }
        }
        let group = match found.iter_mut().find(|g| g.name == name) {
            Some(group) => group,
            None => {
                found.push(Group {
                    name: name.to_owned(),
                    lines: Vec::new(),
                });
                found.last_mut().expect("it was just added")
            }
        };
        if !group.lines.contains(&line) {
            group.lines.push(line);
        }
    }
    let rank = |g: &Group| {
        ORDER
            .iter()
            .position(|o| *o == g.name)
            .unwrap_or(ORDER.len())
    };
    found.sort_by_key(rank);
    found
}

/// How a key is written, by the options of the cheatsheet.
fn key_name(key: &str, opts: &Options) -> String {
    let on = |name: &str| opts.enabled(&format!("cheatsheet.{name}"));
    if key == "Super" {
        let own = opts.text("cheatsheet.superKey");
        // The default is a picture of a Nerd Font, which may not be there.
        return if on("useMacSymbol") {
            "⌘".into()
        } else if own.is_empty() || !opts.changed("cheatsheet.superKey") {
            "Super".into()
        } else {
            own.into()
        };
    }
    if on("useMacSymbol") {
        let symbol = match key {
            "Ctrl" => "⌃",
            "Alt" => "⌥",
            "Shift" => "⇧",
            "Tab" | "TAB" => "⇥",
            "Return" => "↩",
            "BackSpace" => "⌫",
            "Delete" => "⌦",
            "Escape" => "⎋",
            _ => "",
        };
        if !symbol.is_empty() {
            return symbol.into();
        }
    }
    if on("useFnSymbol")
        && let Some(number) = key.strip_prefix('F')
        && number.parse::<u8>().is_ok()
    {
        return format!("ƒ{number}");
    }
    let mouse = on("useMouseSymbol");
    let name = match key {
        "mouse_up" => {
            if mouse {
                "🖱↓"
            } else {
                "Scroll ↓"
            }
        }
        "mouse_down" => {
            if mouse {
                "🖱↑"
            } else {
                "Scroll ↑"
            }
        }
        "mouse:272" => {
            if mouse {
                "🖱L"
            } else {
                "LMB"
            }
        }
        "mouse:273" => {
            if mouse {
                "🖱R"
            } else {
                "RMB"
            }
        }
        "mouse:274" => {
            if mouse {
                "🖱M"
            } else {
                "MMB"
            }
        }
        "Prior" | "Page_Up" => {
            if mouse {
                "⇞"
            } else {
                "Page ↑"
            }
        }
        "Next" | "Page_Down" => {
            if mouse {
                "⇟"
            } else {
                "Page ↓"
            }
        }
        "slash" => "/",
        "period" => ".",
        "minus" => "−",
        "equal" => "=",
        "semicolon" => ";",
        "apostrophe" => "'",
        "bracketleft" => "[",
        "bracketright" => "]",
        "Return" => "Enter",
        "Escape" => "Esc",
        "SPACE" => "Space",
        "TAB" => "Tab",
        "XF86AudioRaiseVolume" => "Volume +",
        "XF86AudioLowerVolume" => "Volume −",
        "XF86AudioMute" => "Mute",
        "XF86AudioMicMute" => "Mic mute",
        "XF86AudioPlay" => "Play",
        "XF86AudioPause" => "Pause",
        "XF86AudioStop" => "Stop",
        "XF86AudioNext" => "Next",
        "XF86AudioPrev" => "Previous",
        "XF86MonBrightnessUp" => "Brightness +",
        "XF86MonBrightnessDown" => "Brightness −",
        "<Number>" => text("Number", "Sayı"),
        "<Direction>" => text("Arrow", "Yön"),
        other => other,
    };
    name.into()
}

/// Puts the groups into columns that are at most `room` high. A group that is
/// higher than that goes on in the next one.
fn columns(groups: &[Group], room: f64, line: f64) -> Vec<Vec<Group>> {
    /// A heading with the spacing around it.
    const HEAD: f64 = 48.0;
    let mut columns: Vec<Vec<Group>> = vec![Vec::new()];
    let mut left = room;
    for group in groups {
        let mut lines = &group.lines[..];
        while !lines.is_empty() {
            let fit = ((left - HEAD) / line).floor().max(0.) as usize;
            // Two lines on their own below a heading look lost.
            if fit < lines.len().min(3) && left < room {
                columns.push(Vec::new());
                left = room;
                continue;
            }
            let (now, later) = lines.split_at(fit.clamp(1, lines.len()));
            let column = columns.last_mut().expect("there is one");
            column.push(Group {
                name: group.name.clone(),
                lines: now.to_vec(),
            });
            left -= HEAD + line * now.len() as f64;
            lines = later;
        }
    }
    columns
}

fn heading(name: &str) -> SharedString {
    match name {
        "Shell" => text("Shell", "Kabuk"),
        "App" => text("Apps", "Uygulamalar"),
        "Window" => text("Window", "Pencere"),
        "Workspace" => text("Workspace", "Çalışma alanı"),
        "Utilities" => text("Utilities", "Araçlar"),
        "Media" => text("Media", "Medya"),
        "Screen" => text("Screen", "Ekran"),
        "Session" => text("Session", "Oturum"),
        other => return other.into(),
    }
    .into()
}

fn elements() -> Vec<Element> {
    let rows = ELEMENTS.lines().filter(|line| !line.starts_with('#'));
    rows.filter_map(|row| {
        let mut part = row.split('\t');
        Some(Element {
            row: part.next()?.parse().ok()?,
            column: part.next()?.parse().ok()?,
            number: part.next()?.parse().ok()?,
            symbol: part.next()?.into(),
            name: part.next()?.into(),
            weight: part.next()?.into(),
        })
    })
    .collect()
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<CheatsheetWindow, PlatformError> {
    let ui = CheatsheetWindow::new()?;
    connect!(ui, dispatch, { on_leave() => Message::View(super::Event::Close) });
    Ok(ui)
}

fn model<T: Clone + 'static>(rows: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from_iter(rows))
}

impl Panel {
    pub(super) fn open_cheatsheet(&mut self) -> Task<Message> {
        let load = async { futures::join!(ipc::binds(), ipc::monitors()) };
        let sheet = &mut self.views.cheatsheet;
        let elements_wanted = sheet.elements.is_none();
        if elements_wanted {
            sheet.elements = Some(model(elements()));
        }
        Task::perform(load, |(binds, monitors)| {
            let binds = binds.unwrap_or_else(|err| {
                log::warn!("cheatsheet: {err}");
                Vec::new()
            });
            let used = monitors.unwrap_or_default().into_iter().find(|m| m.focused);
            let height = used.map_or(1080., |m| m.size().1);
            Message::View(super::Event::Cheatsheet(Event::Loaded(binds, height)))
        })
    }

    pub fn sync_cheatsheet(&self, ui: &CheatsheetWindow) {
        apply_look(ui, &self.look);
        let opts = &self.config.impulse;
        ui.set_key_size(font_size(opts, "key") as f32);
        ui.set_text_size(font_size(opts, "comment") as f32);
        ui.set_title_family(opts.text("appearance.fonts.title").into());
        ui.set_close_label(text("Close", "Kapat").into());
        let tabs = [
            text("Keybinds", "Kısayollar"),
            text("Elements", "Elementler"),
        ];
        ui.set_tabs(refreshed(ui.get_tabs(), tabs.map(Into::into).into()));
        let sheet = &self.views.cheatsheet;
        ui.set_elements(sheet.elements.clone().unwrap_or_default());
        ui.set_columns(sheet.columns.clone());
    }
}

#[cfg(test)]
mod tests {
    use koon_m3::testing::Ui;
    use koon_m3::{App, Task};
    use koon_theme::testing::settle;

    use super::super::View;
    use super::*;

    fn bind(modmask: u32, key: &str, description: &str) -> Bind {
        Bind {
            modmask,
            key: key.into(),
            description: description.into(),
            ..Bind::default()
        }
    }

    fn binds() -> Vec<Bind> {
        let mut all = vec![
            bind(0, "Super_L", "Shell: Search"),
            bind(64, "TAB", "Shell: Overview"),
            bind(68, "R", "Shell: Reload"),
            bind(64, "Return", "App: Terminal"),
            bind(64, "mouse:272", "Window: Move"),
            bind(64, "code:87", ""),
        ];
        for i in 1..=9 {
            all.push(bind(64, &i.to_string(), &format!("Workspace: Focus {i}")));
        }
        for way in ["left", "right", "up", "down"] {
            all.push(bind(72, way, &format!("Window: Focus {way}")));
        }
        all
    }

    #[test]
    fn numbers_and_directions_are_shown_once() {
        let groups = groups(&binds());
        let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Shell", "App", "Window", "Workspace"]);
        assert_eq!(groups[3].lines.len(), 1);
        assert_eq!(groups[3].lines[0].text, "Focus <Number>");
        assert_eq!(groups[2].lines[1].key, "<Direction>");
        assert_eq!(groups[0].lines[0].held, ["Super"]);
        assert_eq!(groups[0].lines[2].held, ["Ctrl", "Super"]);
    }

    #[test]
    fn a_long_group_goes_on_in_the_next_column() {
        let lines = |n: usize| {
            (0..n)
                .map(|i| Line {
                    held: Vec::new(),
                    key: i.to_string(),
                    text: String::new(),
                })
                .collect::<Vec<_>>()
        };
        let group = |name: &str, n| Group {
            name: name.into(),
            lines: lines(n),
        };
        let columns = columns(&[group("a", 4), group("b", 25)], 48. + 20. * 10., 20.);
        assert!(columns.len() >= 3);
        for column in &columns {
            let high: f64 = column
                .iter()
                .map(|g| 48. + 20. * g.lines.len() as f64)
                .sum();
            assert!(high <= 248.);
        }
        let all: usize = columns.iter().flatten().map(|g| g.lines.len()).sum();
        assert_eq!(all, 29, "nothing is lost");
    }

    #[test]
    fn the_table_is_complete() {
        let mut numbers: Vec<_> = elements().iter().map(|e| e.number).collect();
        numbers.sort();
        assert_eq!(numbers, (1..=118).collect::<Vec<_>>());
    }

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = CheatsheetWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &CheatsheetWindow) {
            self.0.sync_cheatsheet(ui);
        }
    }

    #[test]
    fn it_shows_the_shortcuts_and_the_table() {
        koon_core::locale::set_language("en");
        let mut panel = crate::tests::panel();
        let _ = panel.update_view(super::super::Event::Toggle(View::Cheatsheet));
        let mut ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        let loaded = Event::Loaded(binds(), 1080.);
        ui.send(Message::View(super::super::Event::Cheatsheet(loaded)));
        settle();
        ui.shot("cheatsheet", 1600., 900.);
        assert!(ui.shows("Terminal"));
        ui.click("Elements");
        ui.shot("cheatsheet-elements", 1600., 900.);
    }
}
