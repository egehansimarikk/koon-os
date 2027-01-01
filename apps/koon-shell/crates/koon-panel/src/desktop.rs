//! What lies on the wallpaper of every screen: the clock, the weather and, if
//! it moves with the workspaces, the wallpaper itself. swaybg draws it
//! otherwise.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use koon_core::clock_face::{self, ClockFace as Face, Fonts, Formats};
use koon_core::dbus::network::NetworkStatus;
use koon_core::hyprland::screens::Screen as State;
use koon_core::impulse::Options;
use koon_core::placement::{Place, Spot};
use koon_core::weather::Weather;
use koon_core::{locale::text, pictures};
use slint::{Rgb8Pixel, SharedPixelBuffer};

use crate::views::{blocking, quietly};
use crate::*;

pub use koon_core::outputs::Screen;

koon_core::clock_bindings!();

const CLOCK: &str = "background.widgets.clock";
const WEATHER: &str = "background.widgets.weather";
/// Of the weather.
const PILL: f32 = 200.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Widget {
    Clock,
    Weather,
}

#[derive(Clone)]
pub enum Event {
    Screens(Vec<Screen>),
    States(Vec<State>),
    Weather(Result<Box<Weather>, String>),
    Scenery(Box<Scenery>),
    /// Put somewhere else by hand.
    Dropped(Widget, f32, f32),
    /// The clock has another size; `sync` puts it in its place.
    Measured,
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Screens(screens) => write!(f, "Screens({screens:?})"),
            Self::States(states) => write!(f, "States({states:?})"),
            Self::Weather(weather) => write!(f, "Weather({weather:?})"),
            Self::Scenery(_) => f.write_str("Scenery"),
            Self::Dropped(widget, x, y) => write!(f, "Dropped({widget:?}, {x}, {y})"),
            Self::Measured => f.write_str("Measured"),
        }
    }
}

/// What the wallpaper gives, for every screen by its name.
#[derive(Clone, Default)]
pub struct Scenery {
    fonts: Option<Fonts>,
    views: HashMap<String, Spots>,
}

#[derive(Clone, Default)]
struct Spots {
    clock: Option<Spot>,
    weather: Option<Spot>,
    /// The wallpaper in the pixels of the screen, larger than it.
    picture: Option<SharedPixelBuffer<Rgb8Pixel>>,
    /// The picture is higher than it is wide.
    tall: bool,
}

/// The wallpaper of one screen, and its size in logical pixels.
struct Backdrop {
    image: slint::Image,
    size: (f32, f32),
}

#[derive(Default)]
pub struct Desktop {
    pub screens: Vec<Screen>,
    states: Vec<State>,
    pub weather: Option<Weather>,
    pub weather_read: Option<DateTime<Local>>,
    scenery: Scenery,
    backdrops: HashMap<String, Backdrop>,
    /// What the scenery was made from.
    made_from: String,
    wallpaper: Option<PathBuf>,
    /// The one the clock was given its style for.
    styled: Option<PathBuf>,
    /// The request for the weather, and what it is for.
    forecast: Option<(String, Job)>,
}

impl Desktop {
    pub fn wallpaper(&self) -> Option<&PathBuf> {
        self.wallpaper.as_ref()
    }

    pub fn state(&self, screen: &str) -> Option<&State> {
        self.states.iter().find(|s| s.name == screen)
    }

    /// The screen in use.
    pub fn focused(&self) -> Option<&Screen> {
        let focused = |s: &&Screen| self.state(&s.name).is_some_and(|s| s.focused);
        let mut screens = self.screens.iter();
        screens.clone().find(focused).or_else(|| screens.next())
    }

    pub fn is_fullscreen(&self, screen: &str) -> bool {
        self.state(screen).is_some_and(|s| s.fullscreen)
    }
}

fn parallax(o: &Options) -> bool {
    ["enableWorkspace", "enableSidebar"]
        .iter()
        .any(|key| o.enabled(&format!("background.parallax.{key}")) && !o.waffle())
}

fn zoom(o: &Options) -> f32 {
    (o.number("background.parallax.workspaceZoom") as f32).clamp(1., 2.)
}

fn scenery(o: &Options, wallpaper: Option<&Path>, screens: &[Screen]) -> Scenery {
    let picture = wallpaper.and_then(pictures::read);
    let spots = |screen: &Screen| {
        let Some(picture) = &picture else {
            return Spots::default();
        };
        let size = (screen.size.0.max(1) as u32, screen.size.1.max(1) as u32);
        let spot = |widget: &str| Some(Place::of(o, widget).find(picture, size));
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let picture_there = parallax(o).then(|| {
            let (sw, sh) = (screen.pixels.0 as f32, screen.pixels.1 as f32);
            let scale = (sw / w).max(sh / h) * zoom(o);
            let side = |length: f32| (length * scale).round().max(1.) as u32;
            pictures::opaque(picture, side(w), side(h))
        });
        Spots {
            clock: spot(CLOCK),
            weather: spot(WEATHER),
            picture: picture_there,
            tall: h > w,
        }
    };
    let views = screens.iter().map(|s| (s.name.clone(), spots(s)));
    Scenery {
        fonts: Some(Fonts::load(o)),
        views: views.collect(),
    }
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<DesktopWindow, PlatformError> {
    let ui = DesktopWindow::new()?;
    let event = |event| Message::Desktop(event);
    connect!(ui, dispatch, {
        on_clock_dropped(x, y) => event(Event::Dropped(Widget::Clock, x, y)),
        on_clock_measured() => event(Event::Measured),
        on_weather_dropped(x, y) => event(Event::Dropped(Widget::Weather, x, y)),
    });
    Ok(ui)
}

impl Panel {
    pub fn update_desktop(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Screens(screens) => {
                self.desktop.screens = screens;
                return self.refresh_scenery();
            }
            Event::States(states) => {
                self.desktop.states = states;
                return self.bar.load_icons(&self.desktop.states);
            }
            Event::Weather(Ok(weather)) => {
                self.desktop.weather = Some(*weather);
                self.desktop.weather_read = Some(Local::now());
            }
            Event::Measured => {}
            // The last one stays.
            Event::Weather(Err(err)) => {
                log::warn!("no weather: {err}");
            }
            Event::Scenery(scenery) => {
                let backdrop = |(name, spots): (&String, &Spots)| {
                    let picture = spots.picture.clone()?;
                    let screen = self.desktop.screens.iter().find(|s| s.name == *name)?;
                    let scale = screen.size.0 as f32 / screen.pixels.0.max(1) as f32;
                    let side = |pixels: u32| pixels as f32 * scale;
                    let size = (side(picture.width()), side(picture.height()));
                    let image = slint::Image::from_rgb8(picture);
                    Some((name.clone(), Backdrop { image, size }))
                };
                self.desktop.backdrops = scenery.views.iter().filter_map(backdrop).collect();
                self.desktop.scenery = *scenery;
            }
            Event::Dropped(widget, x, y) => {
                let (left, top) = match widget {
                    Widget::Clock => ("background.widgets.clock.x", "background.widgets.clock.y"),
                    Widget::Weather => (
                        "background.widgets.weather.x",
                        "background.widgets.weather.y",
                    ),
                };
                let saving = [
                    self.save_option(left, x.round().into()),
                    self.save_option(top, y.round().into()),
                ];
                return Task::batch(saving);
            }
        }
        Task::none()
    }

    /// Looks at the wallpaper again if something that depends on it changed.
    pub fn refresh_scenery(&mut self) -> Task<Message> {
        let o = &self.config.impulse;
        let clock = o.enabled(&format!("{CLOCK}.enable"));
        let weather = o.enabled(&format!("{WEATHER}.enable"));
        if self.desktop.screens.is_empty() || !(clock || weather || parallax(o)) {
            return Task::none();
        }
        let wallpaper = koon_core::config::wallpaper_path("");
        let fonts: Vec<&str> = ["expressive", "reading", "title"]
            .iter()
            .map(|key| o.text(&format!("appearance.fonts.{key}")))
            .chain([o.text(&format!("{CLOCK}.digital.font.family"))])
            .collect();
        let axes = ["weight", "width", "roundness"]
            .map(|key| o.number(&format!("{CLOCK}.digital.font.{key}")));
        let key = format!(
            "{wallpaper:?} {:?} {:?} {:?} {:?} {fonts:?} {axes:?}",
            self.desktop.screens,
            Place::of(o, CLOCK),
            Place::of(o, WEATHER),
            parallax(o).then(|| zoom(o)),
        );
        if key == self.desktop.made_from {
            return Task::none();
        }
        self.desktop.made_from = key;
        self.desktop.wallpaper.clone_from(&wallpaper);
        let (o, screens) = (o.clone(), self.desktop.screens.clone());
        let work = blocking(move || scenery(&o, wallpaper.as_deref(), &screens));
        Task::perform(work, |scenery| match scenery {
            Some(scenery) => Message::Desktop(Event::Scenery(Box::new(scenery))),
            None => Message::Finished,
        })
    }

    /// Lets the AI say what a new wallpaper shows, for a clock that suits it.
    pub fn follow_styling(&mut self) -> Task<Message> {
        let o = &self.config.impulse;
        if !o.enabled("background.widgets.clock.cookie.aiStyling") {
            self.desktop.styled = None;
            return Task::none();
        }
        let Some(wallpaper) = koon_core::config::wallpaper_path("") else {
            return Task::none();
        };
        if self.desktop.styled.as_ref() == Some(&wallpaper) {
            return Task::none();
        }
        self.desktop.styled = Some(wallpaper.clone());
        let o = o.clone();
        quietly(async move {
            let styled = blocking(move || koon_core::clock_styling::choose(&o, &wallpaper));
            if styled.await.ok_or("panicked")?? {
                koon_core::dbus::shell::emit_reload().await?;
            }
            Ok(())
        })
    }

    /// Asks for the weather now and then, while something shows it.
    pub fn follow_weather(&mut self) -> Task<Message> {
        let o = &self.config.impulse;
        let shown = ["bar.weather.enable", "background.widgets.weather.enable"];
        if !shown.iter().any(|key| o.enabled(key)) {
            self.desktop.forecast = None;
            return Task::none();
        }
        let every = o.number("bar.weather.fetchInterval").clamp(5., 1440.) as u64;
        let key = format!(
            "{} {} {} {every}",
            o.text("bar.weather.city"),
            o.enabled("bar.weather.enableGPS"),
            o.enabled("bar.weather.useUSCS"),
        );
        if matches!(&self.desktop.forecast, Some((asked, _)) if *asked == key) {
            return Task::none();
        }
        let stream = futures::stream::unfold((o.clone(), false), move |(o, again)| async move {
            if again {
                tokio::time::sleep(Duration::from_secs(60 * every)).await;
            }
            let options = o.clone();
            let weather = blocking(move || koon_core::weather::load(&options)).await?;
            Some((weather.map(Box::new), (o, true)))
        });
        let (task, job) = Task::job(stream, |weather| Message::Desktop(Event::Weather(weather)));
        self.desktop.forecast = Some((key, job));
        task
    }

    pub fn refresh_weather(&mut self) -> Task<Message> {
        self.desktop.forecast = None;
        self.follow_weather()
    }

    /// The wallpaper is nothing for the network it is shown in.
    fn wallpaper_is_hidden(&self) -> bool {
        let o = &self.config.impulse;
        if !o.enabled("workSafety.enable.wallpaper") {
            return false;
        }
        let network = match &self.status.network {
            Some(NetworkStatus::Wifi { ssid, .. }) => ssid,
            Some(NetworkStatus::Wired { name } | NetworkStatus::Other { name }) => name,
            _ => return false,
        };
        let one_of = |key: &str, text: &str| {
            let text = text.to_lowercase();
            let key = format!("workSafety.triggerCondition.{key}");
            let mut words = o.strings(&key);
            words.any(|word| !word.is_empty() && text.contains(&word.to_lowercase()))
        };
        let wallpaper = self.desktop.wallpaper.as_deref().unwrap_or(Path::new(""));
        one_of("networkNameKeywords", network)
            && one_of("fileKeywords", &wallpaper.to_string_lossy())
    }

    pub fn desktop_is_shown(&self, screen: &Screen) -> bool {
        let o = &self.config.impulse;
        let clock = o.enabled(&format!("{CLOCK}.enable"))
            && !o.enabled(&format!("{CLOCK}.showOnlyWhenLocked"));
        let hidden =
            o.enabled("background.hideWhenFullscreen") && self.desktop.is_fullscreen(&screen.name);
        !hidden
            && (clock
                || o.enabled(&format!("{WEATHER}.enable"))
                || parallax(o)
                || self.wallpaper_is_hidden())
    }

    /// Where between its edges the wallpaper is, from 0 to 1.
    fn wallpaper_place(&self, screen: &Screen, tall: bool) -> (f32, f32) {
        let o = &self.config.impulse;
        let on = |key: &str| o.enabled(&format!("background.parallax.{key}"));
        let shown = o.number("bar.workspaces.shown").max(1.) as f32;
        let along = match self.desktop.state(&screen.name) {
            Some(state) if on("enableWorkspace") && state.workspace > 0 => {
                let all = (state.last_workspace as f32 / shown).ceil() * shown;
                if all > 1. {
                    ((state.workspace - 1) as f32 / (all - 1.)).clamp(0., 1.)
                } else {
                    0.5
                }
            }
            _ => 0.5,
        };
        let vertical = on("vertical") || on("autoVertical") && tall;
        let (mut x, y) = if vertical { (0.5, along) } else { (along, 0.5) };
        if on("enableSidebar") {
            let step = zoom(o) / shown / 2.;
            if self.views.shows_day() {
                x += step;
            }
            if self.views.sidebar_left.is_open() {
                x -= step;
            }
        }
        (x.clamp(0., 1.), y)
    }

    /// Fills the window of a screen. Returns where it takes the pointer.
    pub fn sync_desktop(&self, ui: &DesktopWindow, screen: &Screen) -> InputRegion {
        apply_look(ui, &self.look);
        let o = &self.config.impulse;
        let on = |widget: &str, key: &str| o.enabled(&format!("{widget}.{key}"));
        let size = (screen.size.0 as f32, screen.size.1 as f32);
        ui.set_calm(self.look.calm);
        let covered = self.wallpaper_is_hidden();
        ui.set_covered(covered);
        ui.set_status(if covered {
            text("Wallpaper safety enforced", "Duvar kâğıdı gizlendi").into()
        } else {
            Default::default()
        });
        ui.set_status_icon(glyph(symbolic::SHIELD));

        let spots = self.desktop.scenery.views.get(&screen.name);
        let mut shift = (0., 0.);
        match self.desktop.backdrops.get(&screen.name) {
            Some(backdrop) if parallax(o) && !covered => {
                let place = self.wallpaper_place(screen, spots.is_some_and(|s| s.tall));
                let spare = (
                    (backdrop.size.0 - size.0).max(0.),
                    (backdrop.size.1 - size.1).max(0.),
                );
                ui.set_wallpaper(backdrop.image.clone());
                ui.set_wallpaper_width(backdrop.size.0);
                ui.set_wallpaper_height(backdrop.size.1);
                ui.set_wallpaper_x(-spare.0 * place.0);
                ui.set_wallpaper_y(-spare.1 * place.1);
                let factor = o.number("background.parallax.widgetsFactor") as f32 / zoom(o);
                shift = (
                    spare.0 * (0.5 - place.0) * factor,
                    spare.1 * (0.5 - place.1) * factor,
                );
            }
            _ => ui.set_wallpaper(slint::Image::default()),
        }
        ui.set_shift_x(shift.0);
        ui.set_shift_y(shift.1);

        let mut touchable = Vec::new();
        let mut put = |widget: &str, spot: Option<Spot>, (w, h): (f32, f32)| {
            let place = Place::of(o, widget);
            let (x, y) = place.corner(spot, size, (w, h));
            if place.is_by_hand() {
                touchable.push(koon_wayland::Rect {
                    x: (x + shift.0) as i32,
                    y: (y + shift.1) as i32,
                    width: w.ceil() as i32,
                    height: h.ceil() as i32,
                });
            }
            (x, y)
        };

        let clock = on(CLOCK, "enable") && !on(CLOCK, "showOnlyWhenLocked");
        ui.set_clock_shown(clock);
        if clock {
            let formats = Formats {
                time: &o.clock_format(),
                date: &o.date_format(),
            };
            let fonts = self.desktop.scenery.fonts.as_ref();
            let face = Face::new(o, fonts, self.now, formats, self.locale, false);
            ui.set_face(clock_face(&face, ui.get_face()));
            let spot = spots.and_then(|s| s.clock);
            let primary = ui.global::<Theme>().get_primary();
            ui.set_ink(clock_face::on_wallpaper(
                primary,
                spot.is_none_or(|spot| spot.dark),
            ));
            let area = (ui.get_clock_width(), ui.get_clock_height());
            let (x, y) = put(CLOCK, spot, area);
            let middle = (x + area.0 / 2.) / size.0.max(1.);
            ui.set_side(match middle {
                _ if !on(CLOCK, "digital.adaptiveAlignment") => 0,
                ..0.333 => -1,
                0.667.. => 1,
                _ => 0,
            });
            ui.set_clock_x(x);
            ui.set_clock_y(y);
            ui.set_clock_free(Place::of(o, CLOCK).is_by_hand());
        }

        let weather = self.desktop.weather.as_ref();
        let weather = weather.filter(|_| on(WEATHER, "enable"));
        ui.set_weather_shown(weather.is_some());
        if let Some(weather) = weather {
            let (x, y) = put(WEATHER, spots.and_then(|s| s.weather), (PILL, PILL));
            ui.set_weather_x(x);
            ui.set_weather_y(y);
            ui.set_weather_free(Place::of(o, WEATHER).is_by_hand());
            if ui.get_pill().is_empty() {
                ui.set_pill(koon_core::shapes::Shape::pill().path(PILL).into());
            }
            let degrees = weather.temperature.trim_end_matches(['C', 'F']);
            ui.set_temperature(degrees.into());
            ui.set_sky(glyph(weather.icon()));
            ui.set_place(weather.place.as_str().into());
        }
        InputRegion::Only(touchable)
    }
}

/// One window for each screen.
pub struct Desktops {
    windows: Vec<(Screen, LayerWindow<DesktopWindow>)>,
}

impl Desktops {
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
        }
    }

    pub fn sync(&mut self, shell: &Shell, dispatch: &Dispatch<Message>, panel: &Panel) {
        let screens = &panel.desktop.screens;
        self.windows.retain(|(screen, _)| screens.contains(screen));
        for screen in screens {
            if self.windows.iter().any(|(known, _)| known == screen) {
                continue;
            }
            let options = LayerOptions {
                layer: Layer::Bottom,
                keyboard: KeyboardInteractivity::None,
                input: InputRegion::Only(Vec::new()),
                output: OutputChoice::Named(screen.name.clone()),
                ..LayerOptions::overlay("koon-widgets")
            };
            match shell.layer(options, || window(dispatch)) {
                Ok(window) => self.windows.push((screen.clone(), window)),
                Err(err) => log::error!("no widgets on {}: {err}", screen.name),
            }
        }
        for (screen, window) in &self.windows {
            let mut input = InputRegion::Only(Vec::new());
            present(
                window,
                panel.desktop_is_shown(screen),
                |ui| input = panel.sync_desktop(ui, screen),
                |_| {},
            );
            window.update(|options| options.input = input);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_m3::testing::Ui;
    use serde_json::json;

    fn screen() -> Screen {
        Screen {
            name: "DP-1".into(),
            size: (1280, 720),
            pixels: (1280, 720),
        }
    }

    struct Wallpaper(Panel);

    impl koon_m3::App for Wallpaper {
        type Message = Message;
        type Window = DesktopWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &DesktopWindow) {
            self.0.sync_desktop(ui, &screen());
        }
    }

    fn desktop(options: &[(&str, serde_json::Value)]) -> Ui<Wallpaper> {
        let mut panel = crate::tests::panel();
        for (key, value) in options {
            panel.config.impulse = panel.config.impulse.with(key, value.clone());
        }
        panel.now = chrono::TimeZone::with_ymd_and_hms(&Local, 2026, 12, 31, 10, 9, 42).unwrap();
        panel.desktop.screens = vec![screen()];
        let scenery = scenery(&panel.config.impulse, None, &[screen()]);
        panel.desktop.scenery = scenery;
        Ui::new(Wallpaper(panel), |_, dispatch| window(&dispatch))
    }

    #[test]
    fn the_cookie_clock() {
        for (shot, style) in [
            ("desktop-cookie", &[][..]),
            (
                "desktop-cookie-numbers",
                &[
                    (
                        "background.widgets.clock.cookie.dialNumberStyle",
                        json!("numbers"),
                    ),
                    ("background.widgets.clock.cookie.sides", json!(7)),
                    (
                        "background.widgets.clock.cookie.hourHandStyle",
                        json!("hollow"),
                    ),
                    (
                        "background.widgets.clock.cookie.minuteHandStyle",
                        json!("bold"),
                    ),
                    (
                        "background.widgets.clock.cookie.timeIndicators",
                        json!(false),
                    ),
                    ("background.widgets.clock.cookie.dateStyle", json!("rect")),
                    ("time.secondPrecision", json!(true)),
                ],
            ),
            (
                "desktop-cookie-border",
                &[
                    (
                        "background.widgets.clock.cookie.dialNumberStyle",
                        json!("dots"),
                    ),
                    ("background.widgets.clock.cookie.sides", json!(9)),
                    (
                        "background.widgets.clock.cookie.hourHandStyle",
                        json!("classic"),
                    ),
                    (
                        "background.widgets.clock.cookie.minuteHandStyle",
                        json!("classic"),
                    ),
                    (
                        "background.widgets.clock.cookie.secondHandStyle",
                        json!("classic"),
                    ),
                    ("background.widgets.clock.cookie.hourMarks", json!(true)),
                    ("background.widgets.clock.cookie.dateStyle", json!("border")),
                    ("background.widgets.clock.quote.enable", json!(true)),
                    (
                        "background.widgets.clock.quote.text",
                        json!("Slowly but surely"),
                    ),
                    ("time.secondPrecision", json!(true)),
                ],
            ),
        ] {
            let ui = desktop(style);
            ui.shot(shot, 1280., 720.);
            assert!(ui.window.get_clock_shown());
            assert!(ui.window.get_clock_width() >= 230.);
        }
    }

    #[test]
    fn the_clock_is_placed_by_its_real_size() {
        let mut ui = desktop(&[(
            "background.widgets.clock.placementStrategy",
            json!("leastBusy"),
        )]);
        koon_theme::testing::settle();
        ui.apply_sent();
        let place = (ui.window.get_clock_x(), ui.window.get_clock_y());
        // Nothing is left to correct.
        ui.sync();
        assert_eq!(place, (ui.window.get_clock_x(), ui.window.get_clock_y()));
        assert!(ui.window.get_clock_width() >= 230.);
        koon_theme::testing::settle();
        assert!(ui.sent().is_empty(), "it does not go round in circles");
    }

    #[test]
    fn digits_and_the_weather() {
        let mut ui = desktop(&[
            ("background.widgets.clock.style", json!("digital")),
            ("background.widgets.clock.placementStrategy", json!("free")),
            ("background.widgets.weather.enable", json!(true)),
            ("background.widgets.weather.x", json!(700)),
        ]);
        ui.send(Message::Desktop(Event::Weather(Ok(Box::new(Weather {
            code: 116,
            temperature: "12°C".into(),
            place: "Izmir".into(),
            ..Weather::default()
        })))));
        ui.shot("desktop-digital", 1280., 720.);
        assert!(ui.window.get_weather_shown());
        // Both can be moved.
        let InputRegion::Only(places) = ui.app.0.sync_desktop(&ui.window, &screen()) else {
            panic!("it must let clicks through");
        };
        assert_eq!(places.len(), 2);
        assert_eq!((places[0].x, places[1].x), (100, 700));
    }

    #[test]
    fn the_wallpaper_moves_with_the_workspaces() {
        let mut panel = crate::tests::panel();
        panel.config.impulse = panel
            .config
            .impulse
            .with("background.parallax.enableWorkspace", json!(true));
        let state = |workspace| State {
            name: "DP-1".into(),
            workspace,
            last_workspace: 3,
            ..State::default()
        };
        panel.desktop.states = vec![state(1)];
        assert_eq!(panel.wallpaper_place(&screen(), false), (0., 0.5));
        panel.desktop.states = vec![state(10)];
        assert_eq!(panel.wallpaper_place(&screen(), false), (1., 0.5));
    }

    #[test]
    fn some_wallpapers_are_hidden_in_some_networks() {
        let mut panel = crate::tests::panel();
        panel.desktop.wallpaper = Some("/home/me/Anime/1.png".into());
        panel.status.network = Some(NetworkStatus::Wired {
            name: "Company LAN".into(),
        });
        assert!(!panel.wallpaper_is_hidden());
        let key = "workSafety.enable.wallpaper";
        panel.config.impulse = panel.config.impulse.with(key, json!(true));
        assert!(panel.wallpaper_is_hidden());
        panel.status.network = Some(NetworkStatus::Wired {
            name: "Home".into(),
        });
        assert!(!panel.wallpaper_is_hidden());
    }
}
