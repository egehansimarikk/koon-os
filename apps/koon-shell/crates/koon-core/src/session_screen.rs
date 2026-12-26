//! What the login screen and the lock screen have in common (`ui/session.slint`):
//! the wallpaper, the clock, and the battery, keyboard layout and network.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Locale};
use futures::{Stream, StreamExt, stream};
use koon_m3::sync_model;
use koon_theme::Seed;
use slint::{Image, Model, ModelRc, SharedString, VecModel};

use crate::clock::{self, Precision};
use crate::dbus::battery::{self, Battery};
use crate::dbus::network::{self, NetworkStatus};
use crate::icons::symbolic;
use crate::pictures::{self, Opaque};
use crate::{config, keyboard, locale};

/// Longest name of a network that is shown.
const NETWORK_CHARACTERS: usize = 18;

#[derive(Debug, Clone)]
pub enum Event {
    Clock(DateTime<Local>),
    Battery(Option<Battery>),
    Network(NetworkStatus),
    /// The wallpaper for a window of this size, if it could be read.
    Wallpaper((u32, u32), Option<Wallpaper>),
}

#[derive(Debug, Clone)]
pub struct Wallpaper {
    picture: Opaque,
    seed: Option<Seed>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Good,
    Warning,
    Danger,
}

/// One of the pills in the corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub icon: &'static [u8],
    pub text: String,
    pub tone: Tone,
}

pub struct Screen {
    locale: Locale,
    clock_format: String,
    date_format: String,
    now: DateTime<Local>,
    battery: Option<Battery>,
    network: NetworkStatus,
    layout: String,
    wallpaper: Option<PathBuf>,
    /// For each size of a window; empty while it is being read.
    pictures: Vec<((u32, u32), Image)>,
    seed: Option<Seed>,
}

impl Screen {
    /// `wallpaper` as in the config; `$KOON_WALLPAPER` if it is not there.
    pub fn new(wallpaper: &str, clock_format: &str, date_format: &str) -> Self {
        Self {
            locale: locale::system_locale(),
            clock_format: clock_format.into(),
            date_format: date_format.into(),
            now: Local::now(),
            battery: None,
            network: NetworkStatus::Unknown,
            layout: keyboard::layout_label(),
            wallpaper: config::wallpaper_path(wallpaper),
            pictures: Vec::new(),
            seed: None,
        }
    }

    /// Everything but the wallpaper, whenever it changes.
    pub fn events(&self) -> impl Stream<Item = Event> + Send + use<> {
        let clock = clock::stream(Precision::of(&self.clock_format)).map(Event::Clock);
        let network = network::stream().map(Event::Network);
        let state = stream::select(battery::stream().map(Event::Battery), network);
        stream::select(clock, state)
    }

    pub fn update(&mut self, event: Event) {
        match event {
            Event::Clock(now) => self.now = now,
            Event::Battery(battery) => self.battery = battery,
            Event::Network(network) => self.network = network,
            Event::Wallpaper(size, Some(wallpaper)) => {
                self.seed = wallpaper.seed;
                let made = self.pictures.iter_mut().find(|(s, _)| *s == size);
                if let Some((_, image)) = made {
                    *image = Image::from_rgb8(wallpaper.picture);
                }
            }
            Event::Wallpaper(_, None) => {}
        }
    }

    /// Reads the wallpaper for a window of `size` pixels, once.
    pub fn fit(&mut self, size: (u32, u32)) -> Option<impl Future<Output = Event> + Send + use<>> {
        let path = self.wallpaper.clone()?;
        if size.0 == 0 || size.1 == 0 || self.pictures.iter().any(|(s, _)| *s == size) {
            return None;
        }
        self.pictures.push((size, Image::default()));
        Some(async move {
            let made = tokio::task::spawn_blocking(move || Wallpaper::read(&path, size)).await;
            Event::Wallpaper(size, made.ok().flatten())
        })
    }

    /// The colour of the wallpaper, once it has been read.
    pub fn seed(&self) -> Option<Seed> {
        self.seed
    }

    pub fn picture(&self, size: (u32, u32)) -> Image {
        let made = self.pictures.iter().find(|(s, _)| *s == size);
        made.map(|(_, image)| image.clone()).unwrap_or_default()
    }

    pub fn time(&self) -> String {
        self.now.format(&self.clock_format).to_string()
    }

    pub fn date(&self) -> String {
        let date = self.now.format_localized(&self.date_format, self.locale);
        date.to_string()
    }

    pub fn statuses(&self) -> Vec<Status> {
        let status = |icon, text, tone| Status { icon, text, tone };
        let battery = self.battery.map(|b| {
            let tone = match b.percent {
                _ if b.charging => Tone::Good,
                0..=15 => Tone::Danger,
                16..=30 => Tone::Warning,
                _ => Tone::Plain,
            };
            let icon = symbolic::battery(b.percent, b.charging);
            status(icon, format!("{}%", b.percent), tone)
        });
        let network = match &self.network {
            NetworkStatus::Wifi { strength, .. } => Some(symbolic::wifi(*strength)),
            NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => Some(symbolic::ETHERNET),
            NetworkStatus::Disconnected => Some(symbolic::OFFLINE),
            // No NetworkManager: nothing to say.
            NetworkStatus::Unknown => None,
        };
        let network = network.map(|icon| {
            let name = truncate(&self.network.label(), NETWORK_CHARACTERS);
            status(icon, name, Tone::Plain)
        });
        let layout = status(symbolic::KEYBOARD, self.layout.clone(), Tone::Plain);
        battery.into_iter().chain([layout]).chain(network).collect()
    }
}

impl Wallpaper {
    fn read(path: &Path, (width, height): (u32, u32)) -> Option<Self> {
        let picture = pictures::read(path)?;
        Some(Self {
            picture: pictures::opaque(&picture, width, height),
            seed: Seed::from_image(&picture),
        })
    }
}

/// At most `max` characters of `text`, with `…` for the rest.
pub fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept = text.chars().take(max.saturating_sub(1));
    kept.chain(['…']).collect()
}

/// The characters of a text for `Digits`.
pub fn characters(text: &str) -> Vec<SharedString> {
    text.chars().map(SharedString::from).collect()
}

/// `model` with other `rows`, or a new one the first time. What a window shows
/// of rows that stay the same is not drawn again.
pub fn refreshed<T: Clone + PartialEq + 'static>(model: ModelRc<T>, rows: Vec<T>) -> ModelRc<T> {
    match model.as_any().downcast_ref::<VecModel<T>>() {
        Some(own) => {
            sync_model(own, rows);
            model
        }
        None => ModelRc::new(VecModel::from(rows)),
    }
}

/// Connects a window to a [`Screen`]. Use it once, next to `ui_bindings!`; the
/// root file must export `Kind`, `Pill` and `Session`.
#[macro_export]
macro_rules! session_bindings {
    () => {
        /// Shows the wallpaper, the clock and the pills of `screen`.
        fn apply_screen<W>(ui: &W, screen: &$crate::session_screen::Screen)
        where
            W: slint::ComponentHandle,
            for<'a> Session<'a>: slint::Global<'a, W>,
        {
            use $crate::session_screen::{Tone, characters, refreshed};
            let session = ui.global::<Session>();
            let size = ui.window().size();
            session.set_wallpaper(screen.picture((size.width, size.height)));
            let time = screen.time();
            session.set_time(refreshed(session.get_time(), characters(&time)));
            session.set_time_text(time.into());
            session.set_date(screen.date().into());
            let pill = |status: $crate::session_screen::Status| Pill {
                icon: $crate::icons::glyph(status.icon),
                text: status.text.into(),
                kind: match status.tone {
                    Tone::Plain => Kind::Idle,
                    Tone::Good => Kind::Ok,
                    Tone::Warning => Kind::Warn,
                    Tone::Danger => Kind::Err,
                },
            };
            let pills = screen.statuses().into_iter().map(pill).collect();
            session.set_pills(refreshed(session.get_pills(), pills));
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_battery_is_red_unless_it_charges() {
        let mut screen = Screen::new("", "%H:%M", "%d");
        let tone = |screen: &Screen| screen.statuses()[0].tone;
        assert_eq!(screen.statuses().len(), 1, "only the keyboard layout");
        for (percent, charging, expected) in [
            (80, false, Tone::Plain),
            (30, false, Tone::Warning),
            (15, false, Tone::Danger),
            (15, true, Tone::Good),
        ] {
            screen.update(Event::Battery(Some(Battery { percent, charging })));
            assert_eq!(tone(&screen), expected, "{percent}");
        }
        screen.update(Event::Network(NetworkStatus::Wifi {
            ssid: "A network with a very long name".into(),
            strength: 90,
        }));
        assert_eq!(screen.statuses()[2].text, "A network with a …");
    }

    #[tokio::test]
    async fn the_wallpaper_is_read_once_for_each_size() {
        let path = std::env::temp_dir().join(format!("koon-screen-{}.png", std::process::id()));
        let green = image::RgbImage::from_pixel(64, 32, image::Rgb([20, 160, 60]));
        green.save(&path).unwrap();
        let mut screen = Screen::new(path.to_str().unwrap(), "%H:%M", "%d");
        assert!(screen.fit((0, 0)).is_none(), "not on a screen yet");
        let read = screen.fit((40, 30)).unwrap();
        assert!(screen.fit((40, 30)).is_none());
        assert_eq!(screen.picture((40, 30)).size().width, 0);
        let event = read.await;
        std::fs::remove_file(&path).unwrap();
        screen.update(event);
        let size = screen.picture((40, 30)).size();
        assert_eq!((size.width, size.height), (40, 30));
        let [_, r, g, b] = screen.seed().unwrap().rgb().to_be_bytes();
        assert!(g > r && g > b);
    }

    #[test]
    fn a_model_keeps_its_identity() {
        let first = refreshed(ModelRc::default(), characters("10:59"));
        let second = refreshed(first.clone(), characters("11:00"));
        assert!(first == second);
        assert_eq!(second.iter().collect::<Vec<_>>().concat(), "11:00");
    }
}
