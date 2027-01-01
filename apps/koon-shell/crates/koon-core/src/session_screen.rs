//! What the login screen and the lock screen have in common (`ui/session.slint`):
//! the wallpaper, sharp or out of focus, the clock, and the battery, keyboard
//! layout and network.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, Locale};
use futures::{Stream, StreamExt, stream};
use koon_theme::Seed;
use slint::{Image, SharedString};

use crate::clock::{self, Precision};
use crate::dbus::battery::{self, Battery};
use crate::dbus::network::{self, NetworkStatus};
use crate::icons::symbolic;
use crate::pictures::{self, Opaque};
use crate::placement::{Place, Spot};
use crate::ui::truncate;
use crate::{config, keyboard, locale};

/// Longest name of a network that is shown.
const NETWORK_CHARACTERS: usize = 18;

#[derive(Debug, Clone)]
pub enum Event {
    Clock(DateTime<Local>),
    Battery(Option<Battery>),
    Network(NetworkStatus),
    /// Of the keyboard; `None` while there is only one.
    Layout(Option<String>),
    /// The wallpaper for a window of this size, if it could be read.
    Wallpaper((u32, u32), Option<Wallpaper>),
}

#[derive(Debug, Clone)]
pub struct Wallpaper {
    sharp: Option<Opaque>,
    blurred: Option<Opaque>,
    seed: Option<Seed>,
    spot: Option<Spot>,
}

/// How the wallpaper is shown.
#[derive(Debug, Clone, Copy)]
pub struct Backdrop {
    pub sharp: bool,
    /// Out of focus: how far its colours run ([`pictures::blurred`]), and how
    /// much larger it is.
    pub blur: Option<(f32, f32)>,
    /// Something that looks for its place on it.
    pub place: Option<Place>,
}

/// The wallpaper in the size of one window; empty while it is being read.
#[derive(Default)]
struct Pictures {
    size: (u32, u32),
    sharp: Image,
    blurred: Image,
    spot: Option<Spot>,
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
    /// Follow every second, whatever the format says.
    seconds: bool,
    wallpaper: Option<PathBuf>,
    backdrop: Backdrop,
    pictures: Vec<Pictures>,
    seed: Option<Seed>,
}

impl Screen {
    /// `wallpaper` as in the config ([`config::wallpaper_path`]).
    pub fn new(wallpaper: &str, clock_format: &str, date_format: &str) -> Self {
        Self {
            locale: locale::system_locale(),
            clock_format: clock_format.into(),
            date_format: date_format.into(),
            now: Local::now(),
            battery: None,
            network: NetworkStatus::Unknown,
            layout: keyboard::layout_label(),
            seconds: false,
            wallpaper: config::wallpaper_path(wallpaper),
            backdrop: Backdrop {
                sharp: true,
                blur: None,
                place: None,
            },
            pictures: Vec::new(),
            seed: None,
        }
    }

    pub fn with_backdrop(mut self, backdrop: Backdrop) -> Self {
        self.backdrop = backdrop;
        self
    }

    pub fn with_seconds(mut self, seconds: bool) -> Self {
        self.seconds = seconds;
        self
    }

    /// Everything but the wallpaper, whenever it changes.
    pub fn events(&self) -> impl Stream<Item = Event> + Send + use<> {
        let precision = if self.seconds {
            Precision::Second
        } else {
            Precision::of(&self.clock_format)
        };
        let clock = clock::stream(precision).map(Event::Clock);
        let network = network::stream().map(Event::Network);
        let state = stream::select(battery::stream().map(Event::Battery), network);
        stream::select(clock, state)
    }

    pub fn update(&mut self, event: Event) {
        match event {
            Event::Clock(now) => self.now = now,
            Event::Battery(battery) => self.battery = battery,
            Event::Network(network) => self.network = network,
            Event::Layout(Some(layout)) => self.layout = layout.to_uppercase(),
            Event::Layout(None) => {}
            Event::Wallpaper(size, Some(wallpaper)) => {
                self.seed = wallpaper.seed;
                if let Some(made) = self.pictures.iter_mut().find(|p| p.size == size) {
                    let image = |picture: Option<Opaque>| picture.map(Image::from_rgb8);
                    made.sharp = image(wallpaper.sharp).unwrap_or_default();
                    made.blurred = image(wallpaper.blurred).unwrap_or_default();
                    made.spot = wallpaper.spot;
                }
            }
            Event::Wallpaper(_, None) => {}
        }
    }

    /// Reads the wallpaper for a window of `size` pixels, once. `scale` is how
    /// many of them make a logical one.
    pub fn fit(
        &mut self,
        size: (u32, u32),
        scale: f32,
    ) -> Option<impl Future<Output = Event> + Send + use<>> {
        let path = self.wallpaper.clone()?;
        if size.0 == 0 || size.1 == 0 || self.pictures.iter().any(|p| p.size == size) {
            return None;
        }
        self.pictures.push(Pictures {
            size,
            ..Pictures::default()
        });
        let backdrop = self.backdrop;
        Some(async move {
            let read = move || Wallpaper::read(&path, size, scale, backdrop);
            let made = tokio::task::spawn_blocking(read).await;
            Event::Wallpaper(size, made.ok().flatten())
        })
    }

    /// The colour of the wallpaper, once it has been read.
    pub fn seed(&self) -> Option<Seed> {
        self.seed
    }

    /// The wallpaper for a window of `size` pixels: sharp, and out of focus.
    pub fn pictures(&self, size: (u32, u32)) -> (Image, Image) {
        let made = self.pictures.iter().find(|p| p.size == size);
        made.map(|p| (p.sharp.clone(), p.blurred.clone()))
            .unwrap_or_default()
    }

    /// Where [`Backdrop::place`] is in a window of `size` pixels, once the
    /// wallpaper was looked at.
    pub fn spot(&self, size: (u32, u32)) -> Option<Spot> {
        self.pictures.iter().find(|p| p.size == size)?.spot
    }

    pub fn now(&self) -> DateTime<Local> {
        self.now
    }

    pub fn locale(&self) -> Locale {
        self.locale
    }

    pub fn time(&self) -> String {
        self.now.format(&self.clock_format).to_string()
    }

    pub fn date(&self) -> String {
        let date = self.now.format_localized(&self.date_format, self.locale);
        date.to_string()
    }

    /// `None` without one.
    pub fn battery(&self) -> Option<Status> {
        self.battery.map(|b| {
            let tone = match b.percent {
                _ if b.charging => Tone::Good,
                0..=15 => Tone::Danger,
                16..=30 => Tone::Warning,
                _ => Tone::Plain,
            };
            Status {
                icon: symbolic::battery(b.percent, b.charging),
                text: format!("{}%", b.percent),
                tone,
            }
        })
    }

    /// `None` without NetworkManager: there is nothing to say.
    pub fn network(&self) -> Option<Status> {
        let icon = match &self.network {
            NetworkStatus::Wifi { strength, .. } => symbolic::wifi(*strength),
            NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => symbolic::ETHERNET,
            NetworkStatus::Disconnected => symbolic::OFFLINE,
            NetworkStatus::Unknown => return None,
        };
        Some(Status {
            icon,
            text: truncate(&self.network.label(), NETWORK_CHARACTERS),
            tone: Tone::Plain,
        })
    }

    /// Of the keyboard, such as `TR`.
    pub fn layout(&self) -> &str {
        &self.layout
    }

    pub fn statuses(&self) -> Vec<Status> {
        let layout = Status {
            icon: symbolic::KEYBOARD,
            text: self.layout.clone(),
            tone: Tone::Plain,
        };
        let battery = self.battery().into_iter();
        battery.chain([layout]).chain(self.network()).collect()
    }
}

impl Wallpaper {
    fn read(path: &Path, size: (u32, u32), scale: f32, backdrop: Backdrop) -> Option<Self> {
        let picture = pictures::read(path)?;
        let logical = |pixels: u32| ((pixels as f32 / scale.max(0.1)) as u32).max(1);
        let logical = (logical(size.0), logical(size.1));
        let sharp = || pictures::opaque(&picture, size.0, size.1);
        let blurred = |(radius, zoom)| pictures::blurred(&picture, size, radius, zoom);
        Some(Self {
            sharp: backdrop.sharp.then(sharp),
            blurred: backdrop.blur.map(blurred),
            seed: Seed::from_image(&picture),
            spot: backdrop.place.map(|place| place.find(&picture, logical)),
        })
    }
}

/// The characters of a text for `Digits`.
pub fn characters(text: &str) -> Vec<SharedString> {
    text.chars().map(SharedString::from).collect()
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
            use $crate::session_screen::{Tone, characters};
            use $crate::ui::refreshed;
            let session = ui.global::<Session>();
            let size = ui.window().size();
            let (sharp, blurred) = screen.pictures((size.width, size.height));
            session.set_wallpaper(sharp);
            session.set_blurred(blurred);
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
    use slint::{Model, ModelRc};

    use super::*;
    use crate::ui::refreshed;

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
        screen = screen.with_backdrop(Backdrop {
            sharp: true,
            blur: Some((100., 1.1)),
            place: Some(Place::At(5., 5.)),
        });
        assert!(screen.fit((0, 0), 1.).is_none(), "not on a screen yet");
        let read = screen.fit((40, 30), 2.).unwrap();
        assert!(screen.fit((40, 30), 2.).is_none());
        assert_eq!(screen.pictures((40, 30)).0.size().width, 0);
        let event = read.await;
        std::fs::remove_file(&path).unwrap();
        screen.update(event);
        let (sharp, blurred) = screen.pictures((40, 30));
        for size in [sharp.size(), blurred.size()] {
            assert_eq!((size.width, size.height), (40, 30));
        }
        assert!(screen.spot((40, 30)).is_some_and(|s| s.dark));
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
