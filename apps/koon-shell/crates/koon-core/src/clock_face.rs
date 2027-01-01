//! The clock on the wallpaper and on the lock screen: a cookie with hands or
//! large digits. Everything but the hands is made here, once a minute, as
//! paths on a dial of [`DIAL`] pixels (`DesktopClock` in `clock.slint`).

use chrono::{DateTime, Local, Locale, Timelike};

use crate::impulse::Options;
use crate::outline::{Face, Wish};
use crate::shapes::{Shape, bar, disc};

pub const DIAL: f32 = 230.;
const MIDDLE: (f32, f32) = (DIAL / 2., DIAL / 2.);

/// The colour of a layer; `ink` in `clock.slint` knows the numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Ink {
    Cookie,
    /// Marks on the cookie.
    Dial,
    /// Digits and dates on it.
    Info,
    /// Marks on marks.
    Between,
    Tag,
    OnTag,
    Day,
    OnDay,
    Month,
    OnMonth,
}

/// The fonts of the clock. Reads files.
#[derive(Clone)]
pub struct Fonts {
    column: Option<Face>,
    numbers: Option<Face>,
    border: Option<Face>,
    digits: Option<Face>,
}

impl Fonts {
    pub fn load(o: &Options) -> Self {
        let font = |key: &str, weight| Face::load(&Wish::new(o.text(key), weight));
        let digital =
            |key: &str| o.number(&format!("background.widgets.clock.digital.font.{key}")) as f32;
        Self {
            column: font("appearance.fonts.expressive", 700.),
            numbers: font("appearance.fonts.reading", 900.),
            border: font("appearance.fonts.title", 500.),
            digits: Face::load(&Wish {
                family: o
                    .text("background.widgets.clock.digital.font.family")
                    .into(),
                weight: digital("weight"),
                width: digital("width"),
                roundness: digital("roundness"),
            }),
        }
    }
}

/// A path as large as it says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Digits {
    pub path: String,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClockFace {
    /// A cookie with hands, else digits.
    pub cookie: bool,
    pub layers: Vec<(String, i32)>,
    /// Degrees clockwise from the top.
    pub hour: f32,
    pub minute: f32,
    pub second: f32,
    pub hour_hand: String,
    pub minute_hand: String,
    pub second_hand: String,
    pub digits: Vec<Digits>,
    /// Under the digits.
    pub date: String,
    pub quote: String,
    /// What a screen reader says.
    pub time: String,
    /// The digits move when they change.
    pub moves: bool,
}

/// How the time and the date are written (`strftime`).
#[derive(Debug, Clone, Copy)]
pub struct Formats<'a> {
    pub time: &'a str,
    pub date: &'a str,
}

impl ClockFace {
    pub fn new(
        o: &Options,
        fonts: Option<&Fonts>,
        now: DateTime<Local>,
        formats: Formats<'_>,
        locale: Locale,
        locked: bool,
    ) -> Self {
        let clock = |key: &str| format!("background.widgets.clock.{key}");
        let on = |key: &str| o.enabled(&clock(key));
        let style = o.text(&clock(if locked { "styleLocked" } else { "style" }));
        let time = now.format(formats.time).to_string();
        let quote = if on("quote.enable") {
            o.text(&clock("quote.text")).to_owned()
        } else {
            String::new()
        };
        let seconds = o.enabled("time.secondPrecision");
        let mut face = Self {
            cookie: style != "digital",
            quote,
            time: time.clone(),
            moves: on("digital.animateChange"),
            ..Self::default()
        };
        if !face.cookie {
            face.digits = digits(o, fonts, &time);
            if on("digital.showDate") {
                face.date = now.format_localized(formats.date, locale).to_string();
            }
            return face;
        }
        let hand = |key: &str| o.text(&clock(&format!("cookie.{key}HandStyle"))).to_owned();
        let minutes = (now.hour() * 60 + now.minute()) as f32;
        (face.hour, face.minute) = (minutes / 2., minutes * 6.);
        face.second = now.second() as f32 * 6.;
        (face.hour_hand, face.minute_hand) = (hand("hour"), hand("minute"));
        face.second_hand = if seconds {
            hand("second")
        } else {
            "hide".into()
        };
        face.layers = dial(o, fonts, now, &time, locale);
        face
    }
}

/// Whether the clock has to be told of every second.
pub fn needs_seconds(o: &Options, locked: bool) -> bool {
    let clock = |key: &str| format!("background.widgets.clock.{key}");
    let cookie = |key: &str| clock(&format!("cookie.{key}"));
    o.text(&clock(if locked { "styleLocked" } else { "style" })) != "digital"
        && (o.enabled(&cookie("constantlyRotate"))
            || o.enabled("time.secondPrecision") && o.text(&cookie("secondHandStyle")) != "hide")
}

fn digits(o: &Options, fonts: Option<&Fonts>, time: &str) -> Vec<Digits> {
    let Some(font) = fonts.and_then(|f| f.digits.as_ref()) else {
        return Vec::new();
    };
    let size = o.number("background.widgets.clock.digital.font.size") as f32;
    let line = |text: &str| {
        let (width, height) = (font.width(text, size) + 8., font.cap_height(size) + 8.);
        let mut path = String::new();
        font.centered(&mut path, text, size, (width / 2., height / 2.));
        Digits {
            path,
            width,
            height,
        }
    };
    if o.enabled("background.widgets.clock.digital.vertical") {
        // Without AM and PM.
        let parts = time.split([':', ' ']).take(2);
        parts.map(|p| line(&format!("{:0>2}", p.trim()))).collect()
    } else {
        vec![line(time)]
    }
}

fn dial(
    o: &Options,
    fonts: Option<&Fonts>,
    now: DateTime<Local>,
    time: &str,
    locale: Locale,
) -> Vec<(String, i32)> {
    let cookie = |key: &str| format!("background.widgets.clock.cookie.{key}");
    let on = |key: &str| o.enabled(&cookie(key));
    let mut layers = Vec::new();
    let mut add = |path: String, ink: Ink| {
        if !path.is_empty() {
            layers.push((path, ink as i32));
        }
    };

    let sides = o.number(&cookie("sides")).clamp(0., 60.) as usize;
    let shape = if on("useSineCookie") {
        Shape::wavy(sides)
    } else {
        Shape::cookie(sides)
    };
    // Once around in half a minute, in steps: smoothly, it would keep the
    // computer drawing all the time.
    let turn = if on("constantlyRotate") {
        now.second() as f32 * -12.
    } else {
        0.
    };
    add(shape.turned(turn).path(DIAL), Ink::Cookie);

    let mut marks = String::new();
    match o.text(&cookie("dialNumberStyle")) {
        "dots" => {
            for hour in 0..12 {
                let (sin, cos) = (hour as f32 * 30.).to_radians().sin_cos();
                disc(&mut marks, (MIDDLE.0 + 87. * sin, MIDDLE.1 - 87. * cos), 6.);
            }
        }
        "full" => {
            for hour in 0..12 {
                bar(&mut marks, MIDDLE, hour as f32 * 30., 75., 93., 4.);
            }
            for minute in (0..60).filter(|m| m % 5 != 0) {
                bar(&mut marks, MIDDLE, minute as f32 * 6., 86., 93., 2.);
            }
        }
        "numbers" => {
            if let Some(font) = fonts.and_then(|f| f.numbers.as_ref()) {
                let at = |x: f32, y: f32| (MIDDLE.0 + x * 65., MIDDLE.1 + y * 65.);
                for (number, x, y) in [
                    ("3", 1., 0.),
                    ("6", 0., 1.),
                    ("9", -1., 0.),
                    ("12", 0., -1.),
                ] {
                    font.centered(&mut marks, number, 80., at(x, y));
                }
            }
        }
        _ => {}
    }
    add(marks, Ink::Dial);

    let hours = on("hourMarks");
    if hours {
        let (mut plate, mut lines) = (String::new(), String::new());
        disc(&mut plate, MIDDLE, 67.5);
        for hour in 0..12 {
            bar(&mut lines, MIDDLE, hour as f32 * 30., 47.5, 59.5, 4.);
        }
        add(plate, Ink::Dial);
        add(lines, Ink::Between);
    }

    let border = o.text(&cookie("dateStyle"));
    if on("timeIndicators")
        && let Some(font) = fonts.and_then(|f| f.column.as_ref())
    {
        let parts: Vec<String> = time
            .split([':', ' '])
            .filter(|p| !p.is_empty())
            .map(|p| format!("{p:0>2}"))
            .collect();
        let size = |part: &str| {
            let number = part.starts_with(|c: char| c.is_ascii_digit());
            match (number, hours) {
                (true, false) => 68.,
                (true, true) => 40.,
                (false, false) => 26.,
                (false, true) => 20.,
            }
        };
        // Lines are a quarter higher than their letters and overlap by 16.
        let height = |part: &str| size(part) * 1.25 - 16.;
        let all: f32 = parts.iter().map(|p| height(p)).sum::<f32>();
        let mut top = MIDDLE.1 - all / 2.;
        let mut column = String::new();
        for part in &parts {
            let middle = (MIDDLE.0, top + height(part) / 2.);
            font.centered(&mut column, part, size(part), middle);
            top += height(part);
        }
        add(column, Ink::Info);
    }

    let written = |format: &str| now.format_localized(format, locale).to_string();
    match border {
        "bubble" => {
            const SIZE: f32 = 64.;
            let font = fonts.and_then(|f| f.column.as_ref());
            let mut bubble = |shape: Shape, at: f32, text: &str, back: Ink, ink: Ink| {
                let (mut plate, mut words) = (String::new(), String::new());
                shape.draw(&mut plate, (at, at), SIZE);
                if let Some(font) = font {
                    let middle = (at + SIZE / 2., at + SIZE / 2.);
                    font.centered(&mut words, text, 30., middle);
                }
                add(plate, back);
                add(words, ink);
            };
            let (day, month) = (written("%-d"), written("%m"));
            bubble(Shape::pentagon(), 0., &day, Ink::Day, Ink::OnDay);
            bubble(Shape::pill(), DIAL - SIZE, &month, Ink::Month, Ink::OnMonth);
        }
        "border" => {
            if let Some(font) = fonts.and_then(|f| f.border.as_ref()) {
                let text = written("%a %d");
                let start = if o.enabled("time.secondPrecision") {
                    // Opposite to the hand of the seconds.
                    now.second() as f32 * 6. + 180. - 6. * text.chars().count() as f32
                } else {
                    0.
                };
                let mut ring = String::new();
                font.around(&mut ring, &text, 30., (MIDDLE, 90.), (start, 12.));
                add(ring, Ink::Info);
            }
        }
        "rect" => {
            let middle = (DIAL - 10. - 22.5, MIDDLE.1);
            let mut tag = String::new();
            bar(&mut tag, middle, 90., -22.5, 22.5, 30.);
            add(tag, Ink::Tag);
            if let Some(font) = fonts.and_then(|f| f.column.as_ref()) {
                let mut day = String::new();
                font.centered(&mut day, &written("%d"), 20., middle);
                add(day, Ink::OnTag);
            }
        }
        _ => {}
    }
    layers
}

/// The colour of digits on a wallpaper: that of the palette, light on dark
/// places and dark on light ones.
pub fn on_wallpaper(color: slint::Color, dark: bool) -> slint::Color {
    let color = color.to_argb_u8();
    let [r, g, b] = [color.red, color.green, color.blue].map(|c| f32::from(c) / 255.);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let (light, range) = ((high + low) / 2., high - low);
    let wanted = if dark { 0.8 } else { 0.12 };
    // As far from grey as before.
    let strength = if range == 0. {
        0.
    } else {
        range / (1. - (2. * light - 1.0_f32).abs())
    };
    let now = strength * (1. - (2. * wanted - 1.0_f32).abs());
    let part = |c: f32| {
        let away = if range == 0. { 0. } else { (c - light) / range };
        ((wanted + away * now).clamp(0., 1.) * 255.).round() as u8
    };
    slint::Color::from_rgb_u8(part(r), part(g), part(b))
}

/// Fills the `ClockFace` struct of `clock.slint`.
#[macro_export]
macro_rules! clock_bindings {
    () => {
        fn clock_face(face: &$crate::clock_face::ClockFace, old: ClockFace) -> ClockFace {
            let layer = |(path, ink): &(String, i32)| ClockLayer {
                path: path.into(),
                ink: *ink,
            };
            let digits = |line: &$crate::clock_face::Digits| ClockDigits {
                path: line.path.as_str().into(),
                width: line.width,
                height: line.height,
            };
            ClockFace {
                cookie: face.cookie,
                layers: $crate::ui::refreshed(old.layers, face.layers.iter().map(layer).collect()),
                hour: face.hour,
                minute: face.minute,
                second: face.second,
                hour_hand: face.hour_hand.as_str().into(),
                minute_hand: face.minute_hand.as_str().into(),
                second_hand: face.second_hand.as_str().into(),
                digits: $crate::ui::refreshed(old.digits, face.digits.iter().map(digits).collect()),
                date: face.date.as_str().into(),
                quote: face.quote.as_str().into(),
                time: face.time.as_str().into(),
                moves: face.moves,
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn face(o: &Options) -> ClockFace {
        let now = Local.with_ymd_and_hms(2026, 12, 31, 20, 4, 30).unwrap();
        let formats = Formats {
            time: "%H:%M",
            date: "%a, %d/%m",
        };
        ClockFace::new(o, None, now, formats, Locale::en_US, false)
    }

    #[test]
    fn the_hands_point_at_the_time() {
        let face = face(&Options::default());
        assert!(face.cookie);
        assert_eq!((face.hour % 360., face.minute % 360.), (242., 24.));
        // Seconds only if they are wanted.
        assert_eq!(face.second_hand, "hide");
        assert_eq!(face.layers[0].1, Ink::Cookie as i32);
    }

    #[test]
    fn seconds_are_only_followed_when_they_show() {
        let o = Options::default();
        assert!(!needs_seconds(&o, false));
        let o = o.with("time.secondPrecision", json!(true));
        assert!(needs_seconds(&o, false));
        let o = o.with(
            "background.widgets.clock.cookie.secondHandStyle",
            json!("hide"),
        );
        assert!(!needs_seconds(&o, false));
        let o = o.with(
            "background.widgets.clock.cookie.constantlyRotate",
            json!(true),
        );
        assert!(needs_seconds(&o, false));
    }

    #[test]
    fn digits_stand_out_from_the_wallpaper() {
        let color = slint::Color::from_rgb_u8(120, 90, 60);
        let light = on_wallpaper(color, true).to_argb_u8();
        assert!(light.red > light.blue && light.blue > 150, "{light:?}");
        let dark = on_wallpaper(color, false).to_argb_u8();
        assert!(dark.red > dark.blue && dark.red < 80, "{dark:?}");
    }
}
