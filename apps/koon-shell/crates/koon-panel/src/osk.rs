//! The keyboard on the screen. It stays beside the windows, also while a view
//! is open, and never takes the keyboard from the window that is typed in.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use koon_core::connect;
use koon_core::icons::{glyph, symbolic};
use koon_core::impulse::Options;
use koon_core::locale::text;
use koon_core::ui::refreshed;
use koon_core::virtual_keys::{VirtualKeys, modifier};
use koon_m3::{Dispatch, Task};
use slint::PlatformError;

use crate::views::blocking;
use crate::{Message, OskKey, OskWindow, Panel, apply_look};

/// Of a key, and between two of them.
const KEY: f32 = 45.;
const GAP: f32 = 5.;
/// Pressing Shift twice within this time holds it until it is pressed again.
const TWICE: Duration = Duration::from_millis(300);

const TAB: u32 = 15;
const BACKSPACE: u32 = 14;
const ENTER: u32 = 28;
const BACKSLASH: u32 = 43;

/// What is written on the keys. Each row has a character for each key from
/// left to right: alone, with Shift and with AltGr.
struct Layout {
    /// Values of `osk.layout`; the first is the name.
    names: &'static [&'static str],
    /// Of xkeyboard-config.
    xkb: &'static str,
    rows: [[&'static str; 3]; 4],
}

/// In the rows, a character that a key does not have.
const NOTHING: char = ' ';

/// The rows of a keyboard with a tall Enter key have one more key beside it
/// and one beside the left Shift key.
const LAYOUTS: [Layout; 6] = [
    Layout {
        names: &["English (US)", "us", "qwerty"],
        xkb: "us",
        rows: [
            ["`1234567890-=", "~!@#$%^&*()_+", ""],
            ["qwertyuiop[]\\", "QWERTYUIOP{}|", ""],
            ["asdfghjkl;'", "ASDFGHJKL:\"", ""],
            ["zxcvbnm,./", "ZXCVBNM<>?", ""],
        ],
    },
    Layout {
        names: &["Turkish", "tr", "Türkçe Q"],
        xkb: "tr",
        rows: [
            ["\"1234567890*-", "é!'^+%&/()=?_", "<>£#$½¾{[]}\\|"],
            ["qwertyuıopğü", "QWERTYUIOPĞÜ", "@ €¶₺←ûîô  ~"],
            ["asdfghjklşi,", "ASDFGHJKLŞİ;", "âß ª     ´'`"],
            ["<zxcvbnmöç.", ">ZXCVBNMÖÇ:", "|«»¢“”nµ×·˙"],
        ],
    },
    Layout {
        names: &["Turkish (F)", "trf", "Türkçe F"],
        xkb: "tr(f)",
        rows: [
            ["+1234567890/-", "*!\"^$%&'()=?_", "¬¹²#¼½¾{[]}\\|"],
            ["fgğıodrnhpqw", "FGĞIODRNHPQW", "@  ¶ô¥® °£¨~"],
            ["uieaütkmlyşx", "UİEAÜTKMLYŞX", "ûî€âû₺ µ ´#`"],
            ["<jövcçzsb.,", ">JÖVCÇZSB:;", "|«»“¢” §×÷·"],
        ],
    },
    Layout {
        names: &["German", "de", "qwertz"],
        xkb: "de",
        rows: [
            ["^1234567890ß´", "°!\"§$%&/()=?`", "′¹²³¼½¬{[]}\\¸"],
            ["qwertzuiopü+", "QWERTZUIOPÜ*", "@ſ€¶ŧ←↓→øþ¨~"],
            ["asdfghjklöä#", "ASDFGHJKLÖÄ'", "æſðđŋħ ĸł˝^’"],
            ["<yxcvbnm,.-", ">YXCVBNM;:_", "|»«¢„“”µ·…–"],
        ],
    },
    Layout {
        names: &["French", "fr", "azerty"],
        xkb: "fr",
        rows: [
            ["²&é\"'(-è_çà)=", " 1234567890°+", "  ~#{[|`\\^@]}"],
            ["azertyuiop^$", "AZERTYUIOP¨£", "  €        ¤"],
            ["qsdfghjklmù*", "QSDFGHJKLM%µ", ""],
            ["<wxcvbn,;:!", ">WXCVBN?./§", ""],
        ],
    },
    Layout {
        names: &["Russian", "ru", "йцукен"],
        xkb: "ru",
        rows: [
            ["ё1234567890-=", "Ё!\"№;%:?*()_+", ""],
            ["йцукенгшщзхъ\\", "ЙЦУКЕНГШЩЗХЪ/", ""],
            ["фывапролджэ", "ФЫВАПРОЛДЖЭ", ""],
            ["ячсмитьбю.", "ЯЧСМИТЬБЮ,", ""],
        ],
    },
];

/// The keys of the rows, for a flat and for a tall Enter key.
const DIGITS: [u32; 13] = [41, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13];
const UPPER: [u32; 13] = [16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, BACKSLASH];
const HOME: [u32; 12] = [30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, BACKSLASH];
const LOWER: [u32; 11] = [86, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53];

/// The layout that the options name. `qwerty_full`, the default, is that of
/// the real keyboard.
fn layout(options: &Options) -> &'static Layout {
    let wanted = options.text("osk.layout");
    let named = |wanted: &str| {
        let same = |name: &&str| name.eq_ignore_ascii_case(wanted);
        LAYOUTS.iter().find(|l| l.names.iter().any(same))
    };
    named(wanted)
        .or_else(|| {
            let first = |name| {
                let list = std::env::var(name).unwrap_or_default();
                list.split(',').next().unwrap_or_default().to_owned()
            };
            let mut real = first("XKB_DEFAULT_LAYOUT");
            if first("XKB_DEFAULT_VARIANT") == "f" {
                real.push('f');
            }
            named(&real)
        })
        .unwrap_or(&LAYOUTS[0])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Characters: alone, with Shift, with AltGr.
    Types([char; 3]),
    Named,
    /// Stays down until it is pressed again.
    Holds(u32),
}

/// A key and its place.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    code: u32,
    kind: Kind,
    label: &'static str,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// Puts the keys of a row side by side; one with an endless width takes what
/// is left.
struct Rows {
    keys: Vec<Key>,
    y: f32,
}

impl Rows {
    fn add(&mut self, width: f32, height: f32, keys: Vec<(u32, Kind, &'static str, f32)>) {
        let gaps = GAP * (keys.len() as f32 - 1.);
        let fixed: f32 = keys.iter().map(|k| k.3).filter(|w| w.is_finite()).sum();
        let rest = (width - gaps - fixed).max(KEY);
        let mut x = 0.;
        for (code, kind, label, size) in keys {
            let size = if size.is_finite() { size } else { rest };
            // Room without a key.
            if code != 0 {
                self.keys.push(Key {
                    code,
                    kind,
                    label,
                    x,
                    y: self.y,
                    width: size,
                    height,
                });
            }
            x += size + GAP;
        }
        self.y += height + GAP;
    }
}

const REST: f32 = f32::INFINITY;

fn keys(layout: &Layout) -> (Vec<Key>, f32, f32) {
    let width = 15. * KEY + 14. * GAP;
    let tall = layout.rows[3][0].chars().count() == LOWER.len();
    let mut rows = Rows {
        keys: Vec::new(),
        y: 0.,
    };
    let row = |index: usize, codes: &[u32]| -> Vec<(u32, Kind, &'static str, f32)> {
        let [plain, shift, alt] = layout.rows[index].map(|r| r.chars().collect::<Vec<_>>());
        let at = |row: &[char], i: usize| row.get(i).copied().unwrap_or(NOTHING);
        let typed = codes.iter().enumerate().take(plain.len());
        typed
            .map(|(i, code)| {
                let kind = Kind::Types([plain[i], at(&shift, i), at(&alt, i)]);
                (*code, kind, "", KEY)
            })
            .collect()
    };
    let named = |code, label, width| (code, Kind::Named, label, width);
    let holds = |code, modifier, label, width| (code, Kind::Holds(modifier), label, width);
    let functions = [
        "Esc", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    ];
    let codes = [1, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 87, 88];
    let mut top: Vec<_> = codes
        .into_iter()
        .zip(functions)
        .map(|(code, label)| named(code, label, KEY))
        .collect();
    top.push(named(99, "PrtSc", KEY));
    top.push(named(111, text("Del", "Sil"), KEY));
    rows.add(width, KEY * 0.7, top);

    let mut digits = row(0, &DIGITS);
    digits.push(named(BACKSPACE, "Backspace", REST));
    rows.add(width, KEY, digits);

    let mut upper = vec![named(TAB, "Tab", KEY * 1.6)];
    upper.extend(row(1, &UPPER));
    if tall {
        upper.push(named(ENTER, "Enter", REST));
    } else if let Some(last) = upper.last_mut() {
        last.3 = REST;
    }
    rows.add(width, KEY, upper);

    // Holding Shift does what Caps Lock would.
    let mut home = vec![named(0, "", KEY), named(0, "", KEY)];
    home.extend(row(2, &HOME));
    if !tall {
        home.push(named(ENTER, "Enter", REST));
    }
    rows.add(width, KEY, home);

    let shift = modifier::SHIFT;
    let mut lower = vec![holds(42, shift, "Shift", KEY * 2.5)];
    lower.extend(row(3, if tall { &LOWER } else { &LOWER[1..] }));
    lower.push(holds(54, shift, "Shift", REST));
    rows.add(width, KEY, lower);

    let mut last = vec![
        holds(29, modifier::CONTROL, "Ctrl", KEY * 1.3),
        holds(56, modifier::ALT, "Alt", KEY),
        named(57, text("Space", "Boşluk"), REST),
    ];
    last.push(if layout.rows.iter().all(|r| r[2].is_empty()) {
        holds(100, modifier::ALT, "Alt", KEY)
    } else {
        holds(100, modifier::ALT_GR, "AltGr", KEY)
    });
    last.push(named(105, "←", KEY));
    last.push(named(106, "→", KEY));
    last.push(holds(97, modifier::CONTROL, "Ctrl", KEY * 1.3));
    rows.add(width, KEY, last);
    (rows.keys, width, rows.y - GAP)
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Shift {
    #[default]
    Off,
    /// For the next key.
    Once,
    Locked,
}

#[derive(Default)]
pub struct Osk {
    open: bool,
    pub pinned: bool,
    keys: Vec<Key>,
    size: (f32, f32),
    device: Option<VirtualKeys>,
    shift: Shift,
    shift_pressed: Option<Instant>,
    /// Codes of Ctrl, Alt and AltGr that are held.
    held: HashSet<u32>,
    /// Counts the times it was opened, so that a late answer is known.
    turn: u32,
}

#[derive(Debug, Clone)]
pub enum Event {
    Toggle,
    Close,
    Pin,
    Down(usize),
    Up(usize),
    Ready(u32, Result<VirtualKeys, String>),
}

fn event(event: Event) -> Message {
    Message::Osk(event)
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<OskWindow, PlatformError> {
    let ui = OskWindow::new()?;
    connect!(ui, dispatch, {
        on_down(index) => event(Event::Down(index as usize)),
        on_up(index) => event(Event::Up(index as usize)),
        on_pin() => event(Event::Pin),
        on_leave() => event(Event::Close),
    });
    Ok(ui)
}

impl Osk {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Of the card, for the space that it keeps when it is pinned.
    pub fn height(&self) -> i32 {
        self.size.1 as i32 + 20
    }

    fn close(&mut self) {
        self.open = false;
        // Lets go of every key.
        self.device = None;
        self.shift = Shift::Off;
        self.held.clear();
        self.turn += 1;
    }

    fn modifiers(&self) -> u32 {
        let of = |code: &u32| {
            let key = self.keys.iter().find(|k| k.code == *code);
            key.map_or(0, |k| match k.kind {
                Kind::Holds(modifier) => modifier,
                _ => 0,
            })
        };
        let shift = match self.shift {
            Shift::Off => 0,
            Shift::Once | Shift::Locked => modifier::SHIFT,
        };
        self.held.iter().map(of).fold(shift, |a, b| a | b)
    }

    fn tell(&self) {
        if let Some(device) = &self.device {
            device.modifiers(self.modifiers());
        }
    }

    fn down(&mut self, index: usize) {
        let Some(key) = self.keys.get(index) else {
            return;
        };
        if matches!(key.kind, Kind::Types(_) | Kind::Named)
            && let Some(device) = &self.device
        {
            device.press(key.code);
        }
    }

    fn up(&mut self, index: usize, now: Instant) {
        let Some(key) = self.keys.get(index) else {
            return;
        };
        match key.kind {
            Kind::Types(_) | Kind::Named => {
                if let Some(device) = &self.device {
                    device.release(key.code);
                }
                if self.shift == Shift::Once {
                    self.shift = Shift::Off;
                    self.tell();
                }
            }
            Kind::Holds(modifier::SHIFT) => {
                let last = self.shift_pressed.replace(now);
                let twice = last.is_some_and(|last| now.duration_since(last) < TWICE);
                self.shift = match self.shift {
                    Shift::Off => Shift::Once,
                    Shift::Once if twice => Shift::Locked,
                    Shift::Once | Shift::Locked => Shift::Off,
                };
                self.tell();
            }
            Kind::Holds(_) => {
                if !self.held.remove(&key.code) {
                    self.held.insert(key.code);
                }
                self.tell();
            }
        }
    }
}

impl Panel {
    pub fn update_osk(&mut self, message: Event) -> Task<Message> {
        let osk = &mut self.osk;
        match message {
            Event::Toggle if osk.open => osk.close(),
            Event::Close => osk.close(),
            Event::Toggle => {
                let layout = layout(&self.config.impulse);
                let (keys, width, height) = keys(layout);
                osk.turn += 1;
                (osk.keys, osk.size, osk.open) = (keys, (width, height), true);
                let turn = osk.turn;
                let open = async { blocking(|| VirtualKeys::open(layout.xkb)).await };
                return Task::perform(open, move |device| {
                    let device = device.unwrap_or_else(|| Err("it panicked".into()));
                    event(Event::Ready(turn, device))
                });
            }
            Event::Pin => osk.pinned = !osk.pinned,
            Event::Down(index) => osk.down(index),
            Event::Up(index) => osk.up(index, Instant::now()),
            Event::Ready(turn, device) if turn == osk.turn => match device {
                Ok(device) => {
                    osk.device = Some(device);
                    osk.tell();
                }
                Err(err) => log::error!("the keyboard on the screen cannot type: {err}"),
            },
            Event::Ready(..) => {}
        }
        Task::none()
    }

    pub fn sync_osk(&self, ui: &OskWindow) {
        apply_look(ui, &self.look);
        let osk = &self.osk;
        ui.set_pinned(osk.pinned);
        ui.set_pin_label(text("Keep beside the windows", "Pencerelerin yanında tut").into());
        ui.set_hide_label(text("Hide the keyboard", "Klavyeyi gizle").into());
        ui.set_keys_width(osk.size.0);
        ui.set_keys_height(osk.size.1);
        let alt_gr = osk.modifiers() & modifier::ALT_GR != 0;
        let keys = osk.keys.iter().map(|key| {
            let label = match key.kind {
                Kind::Types([plain, shift, alt]) => {
                    let shown = if alt_gr {
                        alt
                    } else if osk.shift == Shift::Off {
                        plain
                    } else {
                        shift
                    };
                    if shown == NOTHING {
                        String::new()
                    } else {
                        shown.to_string()
                    }
                }
                Kind::Holds(modifier::SHIFT) if osk.shift == Shift::Locked => "Caps".into(),
                _ => key.label.to_owned(),
            };
            OskKey {
                x: key.x,
                y: key.y,
                width: key.width,
                height: key.height,
                icon: match key.code {
                    BACKSPACE => glyph(symbolic::BACKSPACE),
                    ENTER => glyph(symbolic::ENTER),
                    _ => slint::Image::default(),
                },
                name: if label.is_empty() { key.label } else { &label }.into(),
                small: matches!(key.kind, Kind::Named) && key.height < KEY
                    || label.chars().count() > 4,
                on: match key.kind {
                    Kind::Holds(modifier::SHIFT) => osk.shift != Shift::Off,
                    Kind::Holds(_) => osk.held.contains(&key.code),
                    _ => false,
                },
                label: label.into(),
            }
        });
        ui.set_keys(refreshed(ui.get_keys(), keys.collect()));
    }
}

#[cfg(test)]
mod tests {
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = OskWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &OskWindow) {
            self.0.sync_osk(ui);
        }
    }

    #[test]
    fn every_layout_has_a_character_for_each_key() {
        for layout in &LAYOUTS {
            let tall = layout.rows[3][0].chars().count() == LOWER.len();
            let counts = if tall {
                [13, 12, 12, 11]
            } else {
                [13, 13, 11, 10]
            };
            for (row, count) in layout.rows.iter().zip(counts) {
                assert_eq!(row[0].chars().count(), count, "{} {row:?}", layout.names[0]);
                assert_eq!(row[1].chars().count(), count, "{} {row:?}", layout.names[0]);
                let alt = row[2].chars().count();
                assert!(alt == 0 || alt == count, "{} {row:?}", layout.names[0]);
            }
            let (keys, width, _) = keys(layout);
            assert!(
                keys.iter().all(|k| k.x + k.width <= width + 0.1),
                "{}",
                layout.names[0]
            );
            let codes: HashSet<u32> = keys.iter().map(|k| k.code).collect();
            assert_eq!(codes.len(), keys.len(), "no key twice");
        }
    }

    #[test]
    fn shift_is_for_one_key_or_until_it_is_pressed_again() {
        let mut osk = Osk {
            keys: keys(&LAYOUTS[0]).0,
            ..Osk::default()
        };
        let at = |code: u32| osk.keys.iter().position(|k| k.code == code).unwrap();
        let (shift, a, ctrl) = (at(42), at(30), at(29));
        let start = Instant::now();
        let later = |ms: u64| start + Duration::from_millis(ms);
        osk.up(shift, later(0));
        assert_eq!(osk.modifiers(), modifier::SHIFT);
        osk.up(a, later(900));
        assert_eq!(osk.modifiers(), 0);
        osk.up(shift, later(2000));
        osk.up(shift, later(2100));
        osk.up(a, later(2500));
        assert_eq!(osk.shift, Shift::Locked);
        osk.up(ctrl, later(2600));
        assert_eq!(osk.modifiers(), modifier::SHIFT | modifier::CONTROL);
        osk.up(shift, later(3000));
        osk.up(ctrl, later(3000));
        assert_eq!(osk.modifiers(), 0);
    }

    #[test]
    fn the_keys_say_what_they_type() {
        let mut panel = crate::tests::panel();
        panel.osk.open = true;
        let layout = &LAYOUTS[1];
        let (keys, width, height) = keys(layout);
        (panel.osk.keys, panel.osk.size) = (keys, (width, height));
        let mut ui = Ui::new(Shown(panel), |_, d| window(&d));
        ui.window.invoke_opening();
        settle();
        ui.shot("osk", 841., 322.);
        assert!(ui.shows("ğ") && ui.shows("Backspace"));
        ui.app.0.osk.shift = Shift::Once;
        ui.app.0.osk.held.insert(29);
        ui.sync();
        settle();
        ui.shot("osk-shift", 841., 322.);
        assert!(ui.shows("Ğ") && !ui.shows("ğ"));
    }
}
