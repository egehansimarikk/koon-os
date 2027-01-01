//! `koon-capture --region`: every screen is frozen in a layer surface of its
//! own, and the region is chosen on it. The picture is cut out of the frozen
//! screens, so menus and videos are what they were when the key was pressed.

use std::cell::RefCell;
use std::fs::File;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder};
use koon_i18n::Lang;
use koon_m3::appearance::Shared;
use koon_m3::{Dispatch, Program, Task, koon_theme, run_program};
use koon_sys::runtime_dir;
use koon_wayland::{LayerOptions, LayerWindow, OutputChoice, Shell};
use slint::{Image, ModelRc, PlatformError, Rgb8Pixel, SharedPixelBuffer, VecModel};
use tokio::process::Command;
use tokio::runtime::Runtime;

use crate::cli::Target;
use crate::options::Options;
use crate::selection::{Area, Point, Selection};
use crate::shot::{self, Geometry, Shot, ShotError, Tools};
use crate::targets::{self, Screen, Target as Place};
use crate::{ClickTarget, SelectWindow, bind_shared, sync_shared};

/// For the pictures of the screens; nobody waits longer for a screenshot.
const FREEZE_TIMEOUT: Duration = Duration::from_secs(5);

type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// What a place on the screen is chosen for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// A picture, which can still be looked at before it goes to the target.
    Shot(Target),
    /// A picture at once, perhaps drawn around.
    Cut { circle: bool },
    /// Only where it is.
    Place,
    /// The colour of one pixel.
    Color,
}

/// What was chosen.
#[derive(Debug, PartialEq, Eq)]
pub enum Chosen {
    Picture(Region, Target),
    /// To draw on before it is saved.
    Edit(Region),
    /// The screen, and the place among all screens.
    Place(String, Geometry),
    Color([u8; 3]),
    /// Something else, which the panel does.
    Other(String),
}

/// Lets the user choose a region and brings it to where `target` says, unless
/// they choose otherwise.
pub fn take(runtime: &Runtime, target: Target, tools: Tools) -> Result<Shot, ShotError> {
    let failed = |path: &Path, e: String| ShotError::Failed(format!("{}: {e}", path.display()));
    match choose(runtime, Want::Shot(target), tools)? {
        Chosen::Picture(region, target) => runtime.block_on(async {
            let path = shot::new_file(target).await?;
            write_png(&path, &region).map_err(|e| failed(&path, e))?;
            shot::deliver(path, target, tools).await
        }),
        Chosen::Edit(region) => runtime.block_on(async {
            let from = shot::new_file(Target::Clipboard).await?;
            write_png(&from, &region).map_err(|e| failed(&from, e))?;
            let to = shot::new_file(Target::File).await?;
            let edited = shot::edit(&from, &to).await;
            let _ = tokio::fs::remove_file(&from).await;
            edited?;
            if to.exists() { shot::deliver(to, target, tools).await } else { Err(ShotError::Cancelled) }
        }),
        Chosen::Other(tool) => {
            let panel = std::process::Command::new("koon-panel").args(["--ctl", &tool]).status();
            match panel {
                Ok(status) if status.success() => Err(ShotError::Cancelled),
                Ok(_) => Err(ShotError::Failed("koon-panel does not answer".into())),
                Err(e) => Err(ShotError::Failed(format!("koon-panel: {e}"))),
            }
        }
        _ => Err(ShotError::Cancelled),
    }
}

/// Lets the user choose a region and writes it to `path`.
pub fn cut(runtime: &Runtime, path: &Path, circle: bool, tools: Tools) -> Result<(), ShotError> {
    match choose(runtime, Want::Cut { circle }, tools)? {
        Chosen::Picture(region, _) => {
            write_png(path, &region).map_err(|e| ShotError::Failed(format!("{}: {e}", path.display())))
        }
        _ => Err(ShotError::Cancelled),
    }
}

/// Held as long as the file is open.
fn lock(dir: &Path) -> Result<File, ShotError> {
    let path = dir.join("koon-capture-region.lock");
    let file = File::create(&path).map_err(|e| ShotError::Failed(format!("{}: {e}", path.display())))?;
    file.try_lock().map_err(|_| ShotError::Cancelled)?;
    Ok(file)
}

fn write_png(path: &Path, region: &Region) -> Result<(), String> {
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut out = std::io::BufWriter::new(file);
    // A 4K screen takes a tenth of the time of the smallest file.
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&region.rgb, region.width, region.height, ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    std::io::Write::flush(&mut out).map_err(|e| e.to_string())
}

/// What was cut out.
#[derive(Debug, PartialEq, Eq)]
pub struct Region {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

fn crop(picture: &Pixels, (x, y, width, height): (u32, u32, u32, u32)) -> Region {
    let bytes = picture.as_bytes();
    let row = |y: u32| (y as usize * picture.width() as usize + x as usize) * 3;
    let rows = (y..y + height).flat_map(|y| &bytes[row(y)..row(y) + width as usize * 3]);
    Region { width, height, rgb: rows.copied().collect() }
}

/// Reads grim's PPM pictures: they need no compression and no decoder.
fn parse_ppm(data: &[u8]) -> Option<Pixels> {
    let mut parts = data.splitn(4, |b| b.is_ascii_whitespace());
    let mut next = || std::str::from_utf8(parts.next()?).ok();
    let (magic, width, height) = (next()?, next()?.parse().ok()?, next()?.parse().ok()?);
    let pixels = parts.next()?.strip_prefix(b"255\n")?;
    let expected = 3_usize.checked_mul(width as usize)?.checked_mul(height as usize)?;
    (magic == "P6" && expected > 0 && pixels.len() == expected)
        .then(|| Pixels::clone_from_slice(pixels, width, height))
}

/// The picture of the screen `output`, in its own pixels.
async fn freeze(output: String) -> Result<Pixels, ShotError> {
    let mut grim = Command::new("grim");
    grim.args(["-t", "ppm", "-o", &output, "-"]).kill_on_drop(true);
    let out = tokio::time::timeout(FREEZE_TIMEOUT, grim.output())
        .await
        .map_err(|_| ShotError::Failed("grim timed out".into()))?
        .map_err(|e| ShotError::Failed(format!("grim: {e}")))?;
    if !out.status.success() {
        return Err(ShotError::Failed(format!(
            "grim failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    parse_ppm(&out.stdout).ok_or_else(|| ShotError::Failed("grim made no picture".into()))
}

type Choice = Rc<RefCell<Option<Chosen>>>;

/// What Hyprland says about windows, screens and layers; empty elsewhere.
async fn hyprctl() -> [String; 3] {
    let ask = async |what: &str| {
        let out = koon_sys::run("hyprctl", &["-j", what], Duration::from_secs(1)).await;
        out.map(|out| out.stdout).unwrap_or_default()
    };
    let (clients, monitors, layers) = tokio::join!(ask("clients"), ask("monitors"), ask("layers"));
    [clients, monitors, layers]
}

/// Shows the frozen screens until something is chosen.
pub fn choose(runtime: &Runtime, want: Want, tools: Tools) -> Result<Chosen, ShotError> {
    if !tools.grim {
        return Err(ShotError::MissingTool("grim"));
    }
    // A second key press while the first selection is open: it would freeze
    // the dimmed screen.
    let _lock = lock(&runtime_dir())?;
    let options = Options::load();
    let failed = |e: &dyn std::fmt::Display| ShotError::Failed(e.to_string());
    let shell = Shell::connect().map_err(|e| failed(&e))?;
    let outputs = shell.outputs();
    if outputs.is_empty() {
        return Err(ShotError::Failed("there is no screen".into()));
    }
    let (pictures, known) = runtime.block_on(async {
        // Before the selection covers them.
        let hyprctl = tokio::spawn(hyprctl());
        // At the same time, so that the screens show the same moment.
        let jobs: Vec<_> = outputs.iter().map(|o| tokio::spawn(freeze(o.name.clone()))).collect();
        let mut pictures = Vec::new();
        for job in jobs {
            pictures.push(job.await.map_err(|e| failed(&e))??);
        }
        let hyprctl = hyprctl.await.unwrap_or_default();
        Ok::<_, ShotError>((pictures, hyprctl))
    })?;
    let point = |(x, y): (i32, i32)| (x as f32, y as f32);
    let screens = outputs.iter().map(|o| Screen {
        name: o.name.clone(),
        position: point(o.position),
        size: point(o.size),
    });
    let screens: Vec<Screen> = screens.collect();
    let clicks = !matches!(want, Want::Color | Want::Cut { circle: true });
    let places = if clicks {
        targets::find(&options, &screens, known.each_ref().map(String::as_str))
    } else {
        Vec::new()
    };

    koon_theme::fonts::init("");
    let choice = Choice::default();
    let boot = |dispatch: Dispatch<Message>| {
        // The app has no translations.
        let shared = Shared::load_in(Lang::En);
        let mut windows = Vec::new();
        for (index, (output, picture)) in outputs.iter().zip(&pictures).enumerate() {
            let options = LayerOptions {
                output: OutputChoice::Named(output.name.clone()),
                ..LayerOptions::overlay("koon-capture")
            };
            let window = shell.layer(options, || window(index, picture, tools, &shared, &dispatch))?;
            let closed = dispatch.clone();
            window.on_closed(move || closed.send(Message::Cancel));
            window.show()?;
            windows.push(window);
        }
        let look =
            if clicks && options.pictures { look_for_pictures(&pictures, &screens) } else { Task::none() };
        let mut state = State::new(want, options.clone(), screens.clone(), pictures.clone());
        state.choice = choice.clone();
        state.set_places(places.clone());
        for window in &windows {
            state.prepare(window);
        }
        Ok((Select { state, screens: windows }, look))
    };
    let result = run_program(boot, || shell.run());
    // The surfaces are gone at once, not when the picture is saved.
    let _ = shell.connection().flush();
    result.map_err(ShotError::Failed)?;
    choice.take().ok_or(ShotError::Cancelled)
}

/// Pictures in the windows; they take a moment, and nobody waits for them.
fn look_for_pictures(pictures: &[Pixels], screens: &[Screen]) -> Task<Message> {
    let looks = pictures.iter().zip(screens).enumerate().map(|(screen, (picture, known))| {
        let (picture, size) = (picture.clone(), known.size);
        let look = async move {
            let look =
                move || targets::pictures(picture.as_bytes(), (picture.width(), picture.height()), size);
            tokio::task::spawn_blocking(look).await.unwrap_or_default()
        };
        Task::perform(look, move |found| Message::Pictures(screen, found))
    });
    Task::batch(looks.collect::<Vec<_>>())
}

#[derive(Debug, Clone, PartialEq)]
enum Message {
    Resized(usize, Point),
    Hover(usize),
    Point(usize, Point),
    Press(usize, Point),
    Drag(Point),
    Release,
    Whole,
    Nudge(Point, bool),
    /// `None` is where the command line wants it.
    Take(Option<Target>),
    Edit,
    Markup,
    Other(String),
    Pictures(usize, Vec<Area>),
    Cancel,
}

struct State {
    want: Want,
    options: Options,
    screens: Vec<Screen>,
    selection: Selection,
    pictures: Vec<Pixels>,
    /// In the order of the selection's targets.
    places: Vec<Place>,
    models: Vec<ModelRc<ClickTarget>>,
    /// What is drawn around something, on one screen.
    line: Vec<Point>,
    /// What is selected is edited at once.
    markup: bool,
    choice: Choice,
    done: bool,
}

impl State {
    fn new(want: Want, options: Options, screens: Vec<Screen>, pictures: Vec<Pixels>) -> Self {
        let mut selection = Selection::new(screens.iter().map(|s| s.size).collect());
        selection.padding = options.padding;
        Self {
            want,
            options,
            models: screens.iter().map(|_| ModelRc::default()).collect(),
            screens,
            selection,
            pictures,
            places: Vec::new(),
            line: Vec::new(),
            markup: false,
            choice: Choice::default(),
            done: false,
        }
    }

    fn set_places(&mut self, places: Vec<Place>) {
        self.selection.targets = places.iter().map(|p| (p.screen, p.area)).collect();
        self.places = places;
        for (screen, model) in self.models.iter_mut().enumerate() {
            let here = self.places.iter().filter(|p| p.screen == screen);
            let targets = here.map(|p| ClickTarget {
                x: p.area.x,
                y: p.area.y,
                width: p.area.w,
                height: p.area.h,
                name: if self.options.labels { p.name.as_str().into() } else { Default::default() },
                picture: p.picture,
            });
            *model = ModelRc::new(VecModel::from(targets.collect::<Vec<_>>()));
        }
    }

    fn finish(&mut self, chosen: Option<Chosen>) -> Task<Message> {
        *self.choice.borrow_mut() = chosen;
        self.done = true;
        Task::exit()
    }

    fn region(&self, (screen, area): (usize, Area)) -> Region {
        crop(&self.pictures[screen], self.pixels(screen, area))
    }

    /// The colour under the pointer.
    fn color(&self) -> Option<(usize, Point, [u8; 3])> {
        let (screen, at) = self.selection.pointer()?;
        let pixel = Area { x: at.0, y: at.1, w: 0.0, h: 0.0 };
        let (x, y, ..) = self.pixels(screen, pixel);
        let rgb = crop(self.pictures.get(screen)?, (x, y, 1, 1)).rgb;
        Some((screen, at, rgb.try_into().ok()?))
    }

    /// Takes what is selected, if something is.
    fn take(&mut self, target: Option<Target>) -> Task<Message> {
        let Some(chosen) = self.selection.chosen() else { return Task::none() };
        let chosen = match self.want {
            Want::Shot(wanted) => Chosen::Picture(self.region(chosen), target.unwrap_or(wanted)),
            Want::Cut { .. } => Chosen::Picture(self.region(chosen), Target::File),
            Want::Place => {
                let (screen, area) = chosen;
                let Screen { name, position, .. } = &self.screens[screen];
                // Video wants an even number of pixels.
                let even = |side: f32| ((side.round() as u32) & !1).max(16);
                let place = Geometry {
                    x: (position.0 + area.x).round() as i32,
                    y: (position.1 + area.y).round() as i32,
                    w: even(area.w),
                    h: even(area.h),
                };
                Chosen::Place(name.clone(), place)
            }
            Want::Color => return Task::none(),
        };
        self.finish(Some(chosen))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // What was still on its way when the choice was made.
            _ if self.done => {}
            Message::Resized(screen, size) => self.selection.resize(screen, size),
            Message::Hover(screen) => self.selection.hover(screen),
            Message::Point(screen, at) => self.selection.point(screen, at),
            Message::Press(screen, at) => {
                self.selection.point(screen, at);
                if self.want == Want::Color {
                    let color = self.color().map(|(_, _, color)| Chosen::Color(color));
                    return self.finish(color);
                }
                self.line = vec![at];
                self.selection.press(screen, at);
            }
            Message::Drag(at) => {
                if self.want == (Want::Cut { circle: true }) && !self.line.is_empty() {
                    self.line.push(at);
                }
                self.selection.drag_to(at);
            }
            Message::Release => {
                self.selection.release();
                if self.want == (Want::Cut { circle: true }) {
                    self.selection
                        .surround(&self.line, self.options.circle_padding + self.options.circle_width / 2.0);
                }
                self.line.clear();
                if self.markup {
                    return self.update(Message::Edit);
                }
                if !matches!(self.want, Want::Shot(_)) {
                    return self.take(None);
                }
            }
            Message::Whole => {
                self.selection.toggle_whole();
                if !matches!(self.want, Want::Shot(_)) {
                    return self.take(None);
                }
            }
            Message::Nudge(by, corner) => self.selection.nudge(by, corner),
            Message::Take(target) => {
                self.selection.release();
                return self.take(target);
            }
            Message::Edit => {
                if let (Want::Shot(_), Some(chosen)) = (self.want, self.selection.chosen()) {
                    let region = self.region(chosen);
                    return self.finish(Some(Chosen::Edit(region)));
                }
            }
            Message::Markup => self.markup = !self.markup,
            Message::Other(tool) => return self.finish(Some(Chosen::Other(tool))),
            Message::Pictures(screen, found) => {
                let picture = |area| Place { screen, area, name: String::new(), picture: true };
                let mut places: Vec<_> = found.into_iter().map(picture).collect();
                places.append(&mut self.places);
                self.set_places(places);
            }
            Message::Cancel => return self.finish(None),
        }
        Task::none()
    }

    fn pixels(&self, screen: usize, area: Area) -> (u32, u32, u32, u32) {
        let picture = &self.pictures[screen];
        area.pixels(self.selection.size_of(screen), (picture.width(), picture.height()))
    }

    fn sync(&self, screen: usize, ui: &SelectWindow) {
        let area = self.selection.on(screen);
        ui.set_selected(area.is_some());
        ui.set_dragging(self.selection.is_dragging());
        ui.set_whole(self.selection.is_whole());
        ui.set_markup(self.markup);
        ui.set_used(self.selection.chosen().is_some());
        if let Some(area) = area {
            ui.set_area_x(area.x);
            ui.set_area_y(area.y);
            ui.set_area_width(area.w);
            ui.set_area_height(area.h);
            let (_, _, w, h) = self.pixels(screen, area);
            ui.set_dimensions(format!("{w} × {h}").into());
        }
        ui.set_targets(self.models[screen].clone());
        // Its number among those of this screen.
        let target = self.selection.target().filter(|t| self.places[*t].screen == screen);
        let before = |t: usize| self.places[..t].iter().filter(|p| p.screen == screen).count();
        ui.set_target(target.map_or(-1, |t| before(t) as i32));
        let line = if area.is_some() { self.line.as_slice() } else { &[] };
        let step =
            |(i, (x, y)): (usize, &Point)| format!("{} {x:.0} {y:.0} ", if i == 0 { 'M' } else { 'L' });
        let line = if matches!(self.want, Want::Cut { circle: true }) { line } else { &[] };
        ui.set_line(line.iter().enumerate().map(step).collect::<String>().into());
        if self.want == Want::Color {
            let color = self.color().filter(|(on, ..)| *on == screen);
            ui.set_has_color(color.is_some());
            if let Some((_, (x, y), [r, g, b])) = color {
                ui.set_area_x(x);
                ui.set_area_y(y);
                ui.set_swatch(slint::Color::from_rgb_u8(r, g, b));
                ui.set_dimensions(hex([r, g, b]).into());
            }
        }
    }

    /// What does not change while it is open.
    fn prepare(&self, ui: &SelectWindow) {
        ui.set_mode(match self.want {
            Want::Shot(_) => 0,
            Want::Cut { circle: true } => 2,
            Want::Color => 3,
            Want::Cut { .. } | Want::Place => 1,
        });
        ui.set_toolbar(self.options.waffle);
        ui.set_aim_lines(self.options.aim_lines);
        ui.set_target_opacity(self.options.opacity);
        ui.set_picture_opacity(self.options.picture_opacity);
        ui.set_line_width(self.options.circle_width);
        ui.set_can_edit(shot::editor(self.options.satty).is_some());
    }
}

pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

struct Select {
    state: State,
    screens: Vec<LayerWindow<SelectWindow>>,
}

impl Program for Select {
    type Message = Message;

    fn update(&mut self, message: Message) -> Task<Message> {
        self.state.update(message)
    }

    fn sync(&mut self) {
        for (index, window) in self.screens.iter().enumerate() {
            if self.state.done {
                let _ = window.hide();
            } else {
                self.state.sync(index, window);
            }
        }
    }
}

/// Makes the window of a screen and connects it to `dispatch`.
fn window(
    index: usize,
    picture: &Pixels,
    tools: Tools,
    shared: &Shared,
    dispatch: &Dispatch<Message>,
) -> Result<SelectWindow, PlatformError> {
    let ui = SelectWindow::new()?;
    bind_shared(&ui, shared, |_| {}, || {});
    sync_shared(&ui, shared);
    ui.set_picture(Image::from_rgb8(picture.clone()));
    ui.set_can_copy(tools.wl_copy);

    let send = |message: Message| {
        let dispatch = dispatch.clone();
        move || dispatch.send(message.clone())
    };
    let send_point = |message: fn(usize, Point) -> Message| {
        let dispatch = dispatch.clone();
        move |x: f32, y: f32| dispatch.send(message(index, (x, y)))
    };
    ui.on_resized(send_point(Message::Resized));
    ui.on_pressed(send_point(Message::Press));
    ui.on_pointed(send_point(Message::Point));
    ui.on_edit(send(Message::Edit));
    ui.on_dragged(send_point(|_, at| Message::Drag(at)));
    ui.on_hovered(send(Message::Hover(index)));
    ui.on_released(send(Message::Release));
    ui.on_toggle_whole(send(Message::Whole));
    ui.on_confirmed(send(Message::Take(None)));
    ui.on_copy(send(Message::Take(Some(Target::Clipboard))));
    ui.on_save(send(Message::Take(Some(Target::File))));
    ui.on_cancelled(send(Message::Cancel));
    ui.on_toggle_markup(send(Message::Markup));
    let other = dispatch.clone();
    ui.on_other(move |tool| other.send(Message::Other(tool.into())));
    let nudge = dispatch.clone();
    ui.on_nudged(move |dx, dy, corner| nudge.send(Message::Nudge((dx, dy), corner)));
    Ok(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 4 × 2 pixels whose red is the column and whose green is the row.
    fn picture() -> Pixels {
        let mut ppm = b"P6\n4 2\n255\n".to_vec();
        ppm.extend((0..2_u8).flat_map(|y| (0..4_u8).flat_map(move |x| [x, y, 0])));
        parse_ppm(&ppm).unwrap()
    }

    #[test]
    fn ppm_pictures_are_read() {
        let picture = picture();
        assert_eq!((picture.width(), picture.height()), (4, 2));
        assert_eq!(&picture.as_bytes()[3..6], [1, 0, 0]);
        // Pixels that look like white space belong to the picture.
        assert!(parse_ppm(b"P6\n1 1\n255\n\n \t").is_some());
        for bad in
            [&b""[..], b"P5\n1 1\n255\nabc", b"P6\n1 1\n255\nab", b"P6\n0 1\n255\n", b"P6\nx 1\n255\nabc"]
        {
            assert!(parse_ppm(bad).is_none());
        }
    }

    #[test]
    fn the_region_is_cut_out_exactly_and_survives_the_file() {
        let region = crop(&picture(), (1, 1, 2, 1));
        assert_eq!(region, Region { width: 2, height: 1, rgb: vec![1, 1, 0, 2, 1, 0] });
        let path = std::env::temp_dir().join(format!("koon-capture-test-{}.png", std::process::id()));
        write_png(&path, &region).unwrap();
        let read = image::open(&path).unwrap().into_rgb8();
        std::fs::remove_file(&path).unwrap();
        assert_eq!((read.dimensions(), read.into_raw()), ((2, 1), region.rgb));
    }

    #[test]
    fn a_second_selection_does_not_start() {
        let dir = std::env::temp_dir().join(format!("koon-capture-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = lock(&dir).unwrap();
        assert_eq!(lock(&dir).unwrap_err(), ShotError::Cancelled);
        drop(first);
        // A process that another test starts has the file until it runs.
        let free = (0..100).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            lock(&dir).is_ok()
        });
        assert!(free);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn state(want: Want) -> State {
        let screen = Screen { name: "A".into(), position: (100.0, 0.0), size: (8.0, 4.0) };
        State::new(want, Options::load(), vec![screen], vec![picture()])
    }

    fn shot(target: Target) -> State {
        state(Want::Shot(target))
    }

    #[test]
    fn a_choice_needs_an_area_and_ends_the_selection() {
        let mut s = shot(Target::FileAndClipboard);
        let _ = s.update(Message::Take(None));
        assert!(!s.done, "nothing is selected yet");
        let _ = s.update(Message::Whole);
        let _ = s.update(Message::Take(None));
        assert!(s.done);
        let Some(Chosen::Picture(region, target)) = s.choice.take() else { panic!() };
        assert_eq!(((region.width, region.height), target), ((4, 2), Target::FileAndClipboard));

        let mut s = shot(Target::FileAndClipboard);
        let _ = s.update(Message::Whole);
        let _ = s.update(Message::Take(Some(Target::Clipboard)));
        assert!(matches!(s.choice.take(), Some(Chosen::Picture(_, Target::Clipboard))));

        let mut s = shot(Target::File);
        let _ = s.update(Message::Whole);
        let _ = s.update(Message::Cancel);
        // Enter came right after Escape.
        let _ = s.update(Message::Take(None));
        assert!(s.done && s.choice.take().is_none());
    }

    /// The window in each state; `KOON_SHOTS=<folder>` saves the pictures.
    #[test]
    fn the_window_sends_what_is_done_to_it() {
        use koon_m3::testing::Ui;
        struct One(State);
        impl koon_m3::App for One {
            type Message = Message;
            type Window = SelectWindow;
            fn update(&mut self, message: Message) -> Task<Message> {
                self.0.update(message)
            }
            fn sync(&self, ui: &SelectWindow) {
                self.0.sync(0, ui);
            }
        }
        let app = |want| {
            let screen = Screen { name: "A".into(), position: (0.0, 0.0), size: (1100.0, 700.0) };
            let picture = Pixels::new(1100, 700);
            let mut state =
                State::new(want, Options { labels: true, ..Options::load() }, vec![screen], vec![picture]);
            let area = |x, y, w, h| Area { x, y, w, h };
            state.set_places(vec![
                Place {
                    screen: 0,
                    area: area(560.0, 120.0, 300.0, 200.0),
                    name: String::new(),
                    picture: true,
                },
                Place {
                    screen: 0,
                    area: area(500.0, 60.0, 500.0, 500.0),
                    name: "firefox".into(),
                    picture: false,
                },
                Place {
                    screen: 0,
                    area: area(40.0, 60.0, 440.0, 500.0),
                    name: "kitty".into(),
                    picture: false,
                },
            ]);
            One(state)
        };
        let app_waffle = || {
            let One(mut state) = app(Want::Shot(Target::FileAndClipboard));
            state.options.waffle = true;
            One(state)
        };
        let new = |want| {
            Ui::new(app(want), |app, dispatch| {
                let tools = Tools { grim: true, wl_copy: true, notify_send: true };
                let ui = window(0, &Pixels::new(1100, 700), tools, &Shared::plain(Lang::En), &dispatch)?;
                app.0.prepare(&ui);
                Ok(ui)
            })
        };
        let mut ui = new(Want::Cut { circle: true });
        ui.send(Message::Press(0, (200.0, 150.0)));
        for at in [(300.0, 100.0), (420.0, 180.0), (330.0, 300.0), (210.0, 240.0), (190.0, 160.0)] {
            ui.send(Message::Drag(at));
        }
        ui.shot("select-circle", 1100.0, 700.0);
        ui.send(Message::Release);
        let taken = ui.app.0.choice.take();
        // As far as the line went, half its width and the space around it.
        assert!(
            matches!(taken, Some(Chosen::Picture(Region { width: 256, height: 226, .. }, _))),
            "{taken:?}"
        );

        let mut ui = new(Want::Color);
        ui.send(Message::Point(0, (300.0, 200.0)));
        ui.shot("select-color", 1100.0, 700.0);
        assert_eq!(ui.window.get_dimensions(), "#000000");
        ui.send(Message::Press(0, (300.0, 200.0)));
        assert_eq!(ui.app.0.choice.take(), Some(Chosen::Color([0; 3])));

        let mut ui = new(Want::Place);
        ui.send(Message::Point(0, (100.0, 200.0)));
        ui.shot("select-target", 1100.0, 700.0);
        assert_eq!(ui.window.get_target(), 2);
        ui.send(Message::Press(0, (100.0, 200.0)));
        ui.send(Message::Release);
        let place = Geometry { x: 35, y: 55, w: 450, h: 510 };
        assert_eq!(ui.app.0.choice.take(), Some(Chosen::Place("A".into(), place)));

        let app = app(Want::Shot(Target::FileAndClipboard));
        let mut ui = Ui::new(app, |_, dispatch| {
            let tools = Tools { grim: true, wl_copy: true, notify_send: true };
            window(0, &Pixels::new(1100, 700), tools, &Shared::plain(Lang::En), &dispatch)
        });
        ui.sent();
        ui.shot("select-start", 1100.0, 700.0);
        ui.sent();
        ui.send(Message::Press(0, (200.0, 150.0)));
        ui.send(Message::Drag((800.0, 500.0)));
        assert_eq!(ui.window.get_dimensions(), "600 × 350");
        ui.send(Message::Release);
        ui.shot("select-area", 1100.0, 700.0);
        ui.sent();
        assert_eq!(ui.press("Copy"), [Message::Take(Some(Target::Clipboard))]);
        assert_eq!(ui.press("Save"), [Message::Take(Some(Target::File))]);
        assert_eq!(ui.press("Save and copy"), [Message::Take(None)]);
        assert_eq!(ui.press("Cancel"), [Message::Cancel]);

        let waffle = || {
            Ui::new(app_waffle(), |app: &One, dispatch| {
                let tools = Tools { grim: true, wl_copy: true, notify_send: true };
                let ui = window(0, &Pixels::new(1100, 700), tools, &Shared::plain(Lang::En), &dispatch)?;
                app.0.prepare(&ui);
                ui.set_can_edit(true);
                Ok(ui)
            })
        };
        let mut ui = waffle();
        ui.shot("select-waffle", 1100.0, 700.0);
        ui.click("Quick markup (Ctrl+E)");
        ui.send(Message::Press(0, (200.0, 150.0)));
        ui.send(Message::Drag((800.0, 500.0)));
        ui.send(Message::Release);
        assert!(matches!(ui.app.0.choice.take(), Some(Chosen::Edit(Region { width: 600, .. }))));
        let mut ui = waffle();
        ui.shot("select-waffle", 1100.0, 700.0);
        ui.click("Text extractor");
        assert_eq!(ui.app.0.choice.take(), Some(Chosen::Other("region-text".into())));
    }
}
