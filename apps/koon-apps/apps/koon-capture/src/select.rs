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
use slint::{Image, PlatformError, Rgb8Pixel, SharedPixelBuffer};
use tokio::process::Command;
use tokio::runtime::Runtime;

use crate::cli::Target;
use crate::selection::{Area, Point, Selection};
use crate::shot::{self, Shot, ShotError, Tools};
use crate::{SelectWindow, bind_shared, sync_shared};

/// For the pictures of the screens; nobody waits longer for a screenshot.
const FREEZE_TIMEOUT: Duration = Duration::from_secs(5);

type Pixels = SharedPixelBuffer<Rgb8Pixel>;

/// Lets the user choose a region and brings it to where `target` says, unless
/// they choose otherwise.
pub fn take(runtime: &Runtime, target: Target, tools: Tools) -> Result<Shot, ShotError> {
    if !tools.grim {
        return Err(ShotError::MissingTool("grim"));
    }
    // A second key press while the first selection is open: it would freeze
    // the dimmed screen.
    let _lock = lock(&runtime_dir())?;
    let (region, target) = choose(runtime, target, tools)?;
    runtime.block_on(async {
        let path = shot::new_file(target).await?;
        write_png(&path, &region).map_err(|e| ShotError::Failed(format!("{}: {e}", path.display())))?;
        shot::deliver(path, target, tools).await
    })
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
struct Region {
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

type Choice = Rc<RefCell<Option<(Region, Target)>>>;

/// Shows the frozen screens until something is chosen.
fn choose(runtime: &Runtime, target: Target, tools: Tools) -> Result<(Region, Target), ShotError> {
    let failed = |e: &dyn std::fmt::Display| ShotError::Failed(e.to_string());
    let shell = Shell::connect().map_err(|e| failed(&e))?;
    let outputs = shell.outputs();
    if outputs.is_empty() {
        return Err(ShotError::Failed("there is no screen".into()));
    }
    let pictures = runtime.block_on(async {
        // At the same time, so that the screens show the same moment.
        let jobs: Vec<_> = outputs.iter().map(|o| tokio::spawn(freeze(o.name.clone()))).collect();
        let mut pictures = Vec::new();
        for job in jobs {
            pictures.push(job.await.map_err(|e| failed(&e))??);
        }
        Ok::<_, ShotError>(pictures)
    })?;

    koon_theme::fonts::init("");
    let choice = Choice::default();
    let boot = |dispatch: Dispatch<Message>| {
        // The app has no translations.
        let shared = Shared::load_in(Lang::En);
        let mut screens = Vec::new();
        for (index, (output, picture)) in outputs.iter().zip(&pictures).enumerate() {
            let options = LayerOptions {
                output: OutputChoice::Named(output.name.clone()),
                ..LayerOptions::overlay("koon-capture")
            };
            let window = shell.layer(options, || window(index, picture, tools, &shared, &dispatch))?;
            let closed = dispatch.clone();
            window.on_closed(move || closed.send(Message::Cancel));
            window.show()?;
            screens.push(window);
        }
        let size = |o: &koon_wayland::Output| (o.size.0 as f32, o.size.1 as f32);
        let select = Select {
            state: State {
                selection: Selection::new(outputs.iter().map(size).collect()),
                pictures: pictures.clone(),
                target,
                choice: choice.clone(),
                done: false,
            },
            screens,
        };
        Ok((select, Task::none()))
    };
    let result = run_program(boot, || shell.run());
    // The surfaces are gone at once, not when the picture is saved.
    let _ = shell.connection().flush();
    result.map_err(ShotError::Failed)?;
    choice.take().ok_or(ShotError::Cancelled)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Message {
    Resized(usize, Point),
    Hover(usize),
    Press(usize, Point),
    Drag(Point),
    Release,
    Whole,
    Nudge(Point, bool),
    /// `None` is where the command line wants it.
    Take(Option<Target>),
    Cancel,
}

struct State {
    selection: Selection,
    pictures: Vec<Pixels>,
    target: Target,
    choice: Choice,
    done: bool,
}

impl State {
    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            // What was still on its way when the choice was made.
            _ if self.done => {}
            Message::Resized(screen, size) => self.selection.resize(screen, size),
            Message::Hover(screen) => self.selection.hover(screen),
            Message::Press(screen, at) => self.selection.press(screen, at),
            Message::Drag(at) => self.selection.drag_to(at),
            Message::Release => self.selection.release(),
            Message::Whole => self.selection.toggle_whole(),
            Message::Nudge(by, corner) => self.selection.nudge(by, corner),
            Message::Take(target) => {
                self.selection.release();
                if let Some((screen, area)) = self.selection.chosen() {
                    let region = crop(&self.pictures[screen], self.pixels(screen, area));
                    *self.choice.borrow_mut() = Some((region, target.unwrap_or(self.target)));
                    self.done = true;
                    return Task::exit();
                }
            }
            Message::Cancel => {
                self.done = true;
                return Task::exit();
            }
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
        ui.set_used(self.selection.chosen().is_some());
        if let Some(area) = area {
            ui.set_area_x(area.x);
            ui.set_area_y(area.y);
            ui.set_area_width(area.w);
            ui.set_area_height(area.h);
            let (_, _, w, h) = self.pixels(screen, area);
            ui.set_dimensions(format!("{w} × {h}").into());
        }
    }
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
        move || dispatch.send(message)
    };
    let send_point = |message: fn(usize, Point) -> Message| {
        let dispatch = dispatch.clone();
        move |x: f32, y: f32| dispatch.send(message(index, (x, y)))
    };
    ui.on_resized(send_point(Message::Resized));
    ui.on_pressed(send_point(Message::Press));
    ui.on_dragged(send_point(|_, at| Message::Drag(at)));
    ui.on_hovered(send(Message::Hover(index)));
    ui.on_released(send(Message::Release));
    ui.on_toggle_whole(send(Message::Whole));
    ui.on_confirmed(send(Message::Take(None)));
    ui.on_copy(send(Message::Take(Some(Target::Clipboard))));
    ui.on_save(send(Message::Take(Some(Target::File))));
    ui.on_cancelled(send(Message::Cancel));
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

    fn state(target: Target) -> State {
        State {
            selection: Selection::new(vec![(8.0, 4.0)]),
            pictures: vec![picture()],
            target,
            choice: Choice::default(),
            done: false,
        }
    }

    #[test]
    fn a_choice_needs_an_area_and_ends_the_selection() {
        let mut s = state(Target::FileAndClipboard);
        let _ = s.update(Message::Take(None));
        assert!(!s.done, "nothing is selected yet");
        let _ = s.update(Message::Whole);
        let _ = s.update(Message::Take(None));
        assert!(s.done);
        let (region, target) = s.choice.take().unwrap();
        assert_eq!(((region.width, region.height), target), ((4, 2), Target::FileAndClipboard));

        let mut s = state(Target::FileAndClipboard);
        let _ = s.update(Message::Whole);
        let _ = s.update(Message::Take(Some(Target::Clipboard)));
        assert_eq!(s.choice.take().unwrap().1, Target::Clipboard);

        let mut s = state(Target::File);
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
        let app = One(State {
            selection: Selection::new(vec![(1100.0, 700.0)]),
            pictures: vec![Pixels::new(1100, 700)],
            ..state(Target::FileAndClipboard)
        });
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
    }
}
