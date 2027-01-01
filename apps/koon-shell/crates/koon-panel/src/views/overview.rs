//! The workspaces of a screen with their windows, each where it is.
//!
//! What is where comes from Hyprland when it opens, after what was done here,
//! and when a window comes or goes meanwhile.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use futures::{StreamExt, stream};
use koon_core::connect;
use koon_core::hyprland::capture;
use koon_core::hyprland::ipc::{self, Client, Monitor};
use koon_core::impulse::Options;
use koon_core::pictures::{self, Pixels};
use koon_core::ui::refreshed;
use koon_m3::{Dispatch, Task};
use slint::{Image, PlatformError};

use super::search::{self, Search};
use super::task_view::{LARGEST, THUMB, desk_at};
use super::{View, blocking, quietly};
use crate::{Message, OverviewWindow, Panel, SpaceCell, SpaceWindow, apply_look};

const SPACING: f64 = 5.0;
/// Between the grid and the edges of the screen.
const ROOM: f64 = 96.0;

#[derive(Debug, Clone)]
pub enum Event {
    Search(search::Event),
    Loaded(Vec<Monitor>, Vec<Client>),
    Icons(Vec<(String, Option<Pixels>)>),
    Choose(i64),
    Step(i32),
    Focus(String),
    CloseWindow(String),
    /// Where a window was let go in the grid, and how far it was moved.
    Drop(String, [f64; 2], [f64; 2]),
    /// Shows a window that floats on all workspaces, or no more.
    Pin(String),
    Again,
    Shot(Shot),
    Wallpaper(PathBuf, Pixels),
}

/// What was in a window, in the size of the overview and smaller.
#[derive(Debug, Clone)]
pub struct Shot {
    pub address: String,
    pub large: Pixels,
    pub small: Pixels,
}

#[derive(Default)]
pub struct Overview {
    pub search: Search,
    pub(super) monitor: Monitor,
    pub(super) clients: Vec<Client>,
    /// By window class. Kept: programs come back.
    icons: HashMap<String, Image>,
    /// By the address of the window: the large one and the small one.
    pictures: HashMap<String, (Image, Image)>,
    /// The windows with their sizes of which a picture was asked for.
    captured: HashSet<String>,
    /// A small one of the wallpaper, for the task view.
    wallpaper: Option<(PathBuf, Image)>,
}

impl Overview {
    pub fn close(&mut self) {
        self.search.clear();
        self.clients.clear();
        // There are other things in them the next time.
        self.pictures.clear();
        self.captured.clear();
    }

    pub fn picture(&self, client: &Client) -> Image {
        let pictures = self.pictures.get(&client.address);
        pictures.map(|(large, _)| large.clone()).unwrap_or_default()
    }

    pub fn small(&self, client: &Client) -> Image {
        let pictures = self.pictures.get(&client.address);
        pictures.map(|(_, small)| small.clone()).unwrap_or_default()
    }

    pub fn wallpaper(&self) -> Image {
        let wallpaper = self.wallpaper.as_ref();
        wallpaper
            .map(|(_, image)| image.clone())
            .unwrap_or_default()
    }
}

/// Takes pictures of windows, a few at a time. `small` is the scale of the
/// second one.
fn capture(windows: Vec<(Client, (f32, f32))>, radius: f32, small: f32) -> Task<Message> {
    let shot = move |(client, most): (Client, (f32, f32))| async move {
        let large = capture::window(&client, most, radius).await?;
        let width = capture::fit(&client, most).0;
        let factor = client.size[0] as f32 * small / width.max(1.);
        let source = large.clone();
        let small = blocking(move || {
            let side = |side: u32| ((side as f32 * factor).round() as u32).max(1);
            let (width, height) = (side(source.width()), side(source.height()));
            pictures::smaller(&source, width, height)
        });
        Some(Shot {
            address: client.address,
            large,
            small: small.await?,
        })
    };
    let shots = stream::iter(windows).map(shot).buffer_unordered(4);
    let shots = shots.filter_map(|shot| async { shot });
    Task::run(shots, |shot| event(Event::Shot(shot)))
}

fn load(wait: Duration) -> Task<Message> {
    let load = async move {
        tokio::time::sleep(wait).await;
        futures::join!(ipc::monitors(), ipc::clients())
    };
    Task::perform(load, |(monitors, clients)| {
        if let (Err(err), _) | (_, Err(err)) = (&monitors, &clients) {
            log::warn!("overview: {err}");
        }
        event(Event::Loaded(
            monitors.unwrap_or_default(),
            clients.unwrap_or_default(),
        ))
    })
}

pub(super) fn event(event: Event) -> Message {
    Message::View(super::Event::Overview(event))
}

/// The grid, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Grid {
    rows: i64,
    columns: i64,
    /// Of a pixel on the screen.
    scale: f64,
    cell: [f64; 2],
    /// The first workspace on this page.
    first: i64,
    right_to_left: bool,
    bottom_up: bool,
}

impl Grid {
    fn new(opts: &Options, monitor: &Monitor) -> Self {
        let whole = |key: &str| opts.number(key).clamp(1., 10.) as i64;
        let (rows, columns) = (whole("overview.rows"), whole("overview.columns"));
        let (width, height) = monitor.size();
        let [left, top, right, bottom] = monitor.reserved;
        let (w, h) = (
            (width - left - right).max(1.),
            (height - top - bottom).max(1.),
        );
        // A grid that would not fit is made smaller.
        let fit = |space: f64, one: f64, count: i64| {
            ((space - ROOM - SPACING * (count - 1) as f64) / count as f64 / one).max(0.02)
        };
        let scale = opts
            .number("overview.scale")
            .clamp(0.05, 0.6)
            .min(fit(width, w, columns))
            .min(fit(height - ROOM, h, rows));
        let active = monitor.active_workspace.id;
        let shown = rows * columns;
        // Special workspaces are below 1, the empty desktop is far above.
        let page = if (1..=1000).contains(&active) {
            (active - 1) / shown
        } else {
            0
        };
        Self {
            rows,
            columns,
            scale,
            cell: [(w * scale).round(), (h * scale).round()],
            first: page * shown + 1,
            right_to_left: opts.enabled("overview.orderRightLeft"),
            bottom_up: opts.enabled("overview.orderBottomUp"),
        }
    }

    fn size(&self) -> [f64; 2] {
        let side = |count: i64, one: f64| count as f64 * (one + SPACING) - SPACING;
        [
            side(self.columns, self.cell[0]),
            side(self.rows, self.cell[1]),
        ]
    }

    /// Column and row of a workspace, if it is on this page.
    fn place(&self, id: i64) -> Option<(i64, i64)> {
        let at = id - self.first;
        if !(0..self.rows * self.columns).contains(&at) {
            return None;
        }
        let (column, row) = (at % self.columns, at / self.columns);
        Some((
            if self.right_to_left {
                self.columns - 1 - column
            } else {
                column
            },
            if self.bottom_up {
                self.rows - 1 - row
            } else {
                row
            },
        ))
    }

    fn origin(&self, (column, row): (i64, i64)) -> [f64; 2] {
        [
            column as f64 * (self.cell[0] + SPACING),
            row as f64 * (self.cell[1] + SPACING),
        ]
    }

    /// The workspace at a point of the grid.
    fn at(&self, [x, y]: [f64; 2]) -> Option<i64> {
        (0..self.rows * self.columns)
            .map(|i| self.first + i)
            .find(|id| {
                let place = self.place(*id).expect("it is on this page");
                let [left, top] = self.origin(place);
                (left..left + self.cell[0]).contains(&x) && (top..top + self.cell[1]).contains(&y)
            })
    }

    /// Where a window is in the grid: x, y, width, height.
    fn window(&self, monitor: &Monitor, client: &Client) -> Option<[f64; 4]> {
        let [left, top] = self.origin(self.place(client.workspace.id)?);
        let corner = [
            monitor.x + monitor.reserved[0],
            monitor.y + monitor.reserved[1],
        ];
        // Never out of its workspace: what is beyond the screen is cut off.
        let along = |i: usize| {
            let from = ((client.at[i] - corner[i]) * self.scale).clamp(0., self.cell[i] - 12.);
            let long = (client.size[i] * self.scale).min(self.cell[i] - from);
            (from, long.max(12.))
        };
        let ((x, width), (y, height)) = (along(0), along(1));
        Some([left + x, top + y, width, height])
    }
}

/// The pictures of the programs, by the class of their windows.
pub(crate) fn icons(classes: Vec<String>) -> Vec<(String, Option<Pixels>)> {
    let entries = koon_core::desktop::load_all();
    let icon = |class: &str| {
        let entry = entries.iter().find(|e| e.matches_app_id(class));
        let name = entry.and_then(|e| e.icon.clone());
        pictures::icon(name.as_deref().unwrap_or(class), 96)
    };
    classes
        .into_iter()
        .map(|class| {
            let picture = icon(&class);
            (class, picture)
        })
        .collect()
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<OverviewWindow, PlatformError> {
    let ui = OverviewWindow::new()?;
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_step(by) => event(Event::Step(by)),
        on_chosen(id) => event(Event::Choose(id.into())),
        on_window_chosen(address) => event(Event::Focus(address.into())),
        on_window_closed(address) => event(Event::CloseWindow(address.into())),
        on_window_dropped(address, x, y, by_x, by_y) => event(Event::Drop(
            address.into(),
            [x.into(), y.into()],
            [by_x.into(), by_y.into()],
        )),
    });
    search::connect(&ui, dispatch);
    Ok(ui)
}

impl Panel {
    pub(super) fn open_overview(&mut self) -> Task<Message> {
        if !self.config.impulse.waffle() {
            return Task::batch([load(Duration::ZERO), self.open_search()]);
        }
        let overview = &self.views.overview;
        let known = overview.wallpaper.as_ref().map(|(path, _)| path);
        let path = self.desktop.wallpaper();
        let wallpaper = path.filter(|path| Some(*path) != known).cloned();
        let wallpaper = wallpaper.map_or_else(Task::none, |path| {
            let small = |path: PathBuf| {
                let picture = pictures::read(&path)?;
                let height = THUMB as u32 * 2;
                let width = height * picture.width() / picture.height().max(1);
                Some((path, pictures::cover(&picture, width, height)))
            };
            let read = async move { blocking(move || small(path)).await.flatten() };
            Task::perform(read, |read| match read {
                Some((path, picture)) => event(Event::Wallpaper(path, picture)),
                None => Message::Finished,
            })
        });
        Task::batch([load(Duration::ZERO), wallpaper])
    }

    /// Of the windows that are seen and not known in this size.
    fn capture_windows(&mut self) -> Task<Message> {
        let waffle = self.config.impulse.waffle();
        let overview = &mut self.views.overview;
        let monitor = &overview.monitor;
        let grid = Grid::new(&self.config.impulse, monitor);
        let size = |client: &Client| {
            if waffle {
                return Some(LARGEST);
            }
            let [_, _, width, height] = grid.window(monitor, client)?;
            Some((width as f32, height as f32))
        };
        let seen = overview.clients.iter();
        let seen = seen.filter(|c| c.mapped && c.monitor == monitor.id);
        let wanted = seen.filter_map(|client| {
            let key = format!("{} {:?}", client.address, client.size);
            let new = overview.captured.insert(key);
            Some((client.clone(), size(client).filter(|_| new)?))
        });
        let wanted: Vec<_> = wanted.collect();
        if wanted.is_empty() {
            return Task::none();
        }
        let small = THUMB / (monitor.size().1 as f32).max(1.);
        let radius = if waffle { 2. } else { 11. };
        capture(wanted, radius, small)
    }

    /// A window came, went or changed while the overview is open.
    pub fn refresh_overview(&self) -> Task<Message> {
        if self.views.is_open(View::Overview) {
            // What moved has to be where it is going to be.
            let wait = (self.config.impulse).number("hacks.arbitraryRaceConditionDelay");
            load(Duration::from_millis(wait.clamp(0., 1000.) as u64))
        } else {
            Task::none()
        }
    }

    pub(super) fn update_overview(&mut self, message: Event) -> Task<Message> {
        let overview = &mut self.views.overview;
        // An answer to what was closed meanwhile, or done with the last frame.
        let kept = matches!(message, Event::Icons(_) | Event::Wallpaper(..));
        if self.views.open != Some(View::Overview) && !kept {
            return Task::none();
        }
        let then_again = |work: Work| {
            Task::perform(work, |result: Result<(), String>| {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                event(Event::Again)
            })
        };
        match message {
            Event::Search(event) => self.update_search(event),
            Event::Loaded(monitors, clients) => {
                let used = monitors.iter().position(|m| m.focused).unwrap_or(0);
                overview.monitor = monitors.into_iter().nth(used).unwrap_or_default();
                let mut unknown: Vec<String> = clients
                    .iter()
                    .map(|c| c.class.clone())
                    .filter(|class| !overview.icons.contains_key(class))
                    .collect();
                unknown.sort();
                unknown.dedup();
                overview.clients = clients;
                let shots = self.capture_windows();
                // The task view has those of the bar.
                if unknown.is_empty() || self.config.impulse.waffle() {
                    return shots;
                }
                let load = async { blocking(|| icons(unknown)).await.unwrap_or_default() };
                let load = Task::perform(load, |icons| event(Event::Icons(icons)));
                Task::batch([shots, load])
            }
            Event::Shot(shot) => {
                let pictures = (pictures::image(shot.large), pictures::image(shot.small));
                overview.pictures.insert(shot.address, pictures);
                Task::none()
            }
            Event::Wallpaper(path, picture) => {
                overview.wallpaper = Some((path, pictures::image(picture)));
                Task::none()
            }
            Event::Pin(address) => {
                then_again(Box::pin(async move { ipc::pin_window(&address).await }))
            }
            Event::Icons(icons) => {
                let icons = icons.into_iter();
                let icons = icons.map(|(c, p)| (c, p.map(pictures::image).unwrap_or_default()));
                overview.icons.extend(icons);
                Task::none()
            }
            Event::Again => load(Duration::ZERO),
            Event::Choose(id) => {
                Task::batch([self.close_view(), quietly(ipc::focus_workspace(id))])
            }
            Event::Step(by) => then_again(Box::pin(ipc::step_workspace(by))),
            Event::Focus(address) => {
                let focus = quietly(async move { ipc::focus_window(&address).await });
                Task::batch([self.close_view(), focus])
            }
            Event::CloseWindow(address) => {
                then_again(Box::pin(async move { ipc::close_window(&address).await }))
            }
            Event::Drop(address, at, by) => {
                let grid = Grid::new(&self.config.impulse, &overview.monitor);
                let client = overview.clients.iter().find(|c| c.address == address);
                let target = if self.config.impulse.waffle() {
                    desk_at(&overview.monitor, &overview.clients, at)
                } else {
                    grid.at(at)
                };
                let (Some(client), Some(target)) = (client, target) else {
                    return Task::none();
                };
                if client.workspace.id != target {
                    return then_again(Box::pin(async move {
                        ipc::move_window(&address, target).await
                    }));
                }
                if !client.floating {
                    return Task::none();
                }
                let [x, y] = by.map(|by| (by / grid.scale).round() as i32);
                then_again(Box::pin(
                    async move { ipc::shift_window(&address, x, y).await },
                ))
            }
        }
    }

    pub fn sync_overview(&self, ui: &OverviewWindow) {
        apply_look(ui, &self.look);
        let overview = &self.views.overview;
        let opts = &self.config.impulse;
        let monitor = &overview.monitor;
        let grid = Grid::new(opts, monitor);
        self.sync_search(ui);
        ui.set_grid(opts.enabled("overview.enable") && !monitor.name.is_empty());
        ui.set_center_icons(opts.enabled("overview.centerIcons"));
        ui.set_top_gap((monitor.reserved[1] + 8.) as f32);
        let [width, height] = grid.size();
        ui.set_grid_width(width as f32);
        ui.set_grid_height(height as f32);
        ui.set_cell_width(grid.cell[0] as f32);
        ui.set_cell_height(grid.cell[1] as f32);
        let cells = (0..grid.rows * grid.columns).map(|i| {
            let id = grid.first + i;
            let place = grid.place(id).expect("it is on this page");
            let [x, y] = grid.origin(place);
            let (left, right) = (place.0 == 0, place.0 == grid.columns - 1);
            let (top, bottom) = (place.1 == 0, place.1 == grid.rows - 1);
            SpaceCell {
                id: id as i32,
                x: x as f32,
                y: y as f32,
                top_left: top && left,
                top_right: top && right,
                bottom_left: bottom && left,
                bottom_right: bottom && right,
            }
        });
        ui.set_cells(refreshed(ui.get_cells(), cells.collect()));
        let active = grid.place(monitor.active_workspace.id);
        ui.set_has_active(active.is_some());
        if let Some(place) = active {
            let [x, y] = grid.origin(place);
            ui.set_active_x(x as f32);
            ui.set_active_y(y as f32);
        }
        let mut clients: Vec<&Client> = overview
            .clients
            .iter()
            .filter(|c| c.mapped && c.monitor == monitor.id)
            .collect();
        // What floats lies on the others, and the last used on top.
        clients.sort_by_key(|c| (c.floating, std::cmp::Reverse(c.focus_history)));
        let windows = clients.iter().filter_map(|client| {
            let [x, y, width, height] = grid.window(monitor, client)?;
            Some(SpaceWindow {
                address: client.address.as_str().into(),
                title: client.title.as_str().into(),
                program: client.class.as_str().into(),
                icon: overview
                    .icons
                    .get(&client.class)
                    .cloned()
                    .unwrap_or_default(),
                picture: overview.picture(client),
                x: x as f32,
                y: y as f32,
                width: width as f32,
                height: height as f32,
                focused: client.focus_history == 0,
                floating: client.floating,
                xwayland: client.xwayland,
            })
        });
        ui.set_windows(refreshed(ui.get_windows(), windows.collect()));
    }
}

type Work = std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;

#[cfg(test)]
pub(super) mod tests {
    use koon_core::hyprland::ipc::WorkspaceRef;
    use koon_m3::App;
    use koon_m3::testing::Ui;
    use koon_theme::testing::settle;

    use super::*;

    pub fn monitor(active: i64) -> Monitor {
        Monitor {
            name: "DP-1".into(),
            width: 1920.,
            height: 1080.,
            scale: 1.,
            focused: true,
            reserved: [0., 40., 0., 0.],
            active_workspace: WorkspaceRef {
                id: active,
                name: active.to_string(),
            },
            ..Monitor::default()
        }
    }

    fn client(address: &str, workspace: i64, at: [f64; 2], size: [f64; 2]) -> Client {
        Client {
            address: address.into(),
            mapped: true,
            at,
            size,
            workspace: WorkspaceRef {
                id: workspace,
                name: workspace.to_string(),
            },
            class: "kitty".into(),
            title: format!("Window {address}"),
            focus_history: i64::from_str_radix(&address[2..], 16).unwrap(),
            ..Client::default()
        }
    }

    #[test]
    fn a_page_is_a_group_of_workspaces() {
        let opts = Options::default();
        let grid = Grid::new(&opts, &monitor(12));
        assert_eq!((grid.rows, grid.columns, grid.first), (2, 5, 11));
        assert_eq!(grid.place(12), Some((1, 0)));
        assert_eq!(grid.place(17), Some((1, 1)));
        assert_eq!(grid.place(10), None);
        // The special workspaces and the empty desktop are not on a page.
        assert_eq!(Grid::new(&opts, &monitor(-98)).first, 1);
        assert_eq!(Grid::new(&opts, &monitor(9999)).first, 1);
        let turned = opts
            .with("overview.orderRightLeft", true.into())
            .with("overview.orderBottomUp", true.into());
        assert_eq!(Grid::new(&turned, &monitor(1)).place(1), Some((4, 1)));
    }

    #[test]
    fn windows_are_where_they_are_on_the_screen() {
        let (opts, screen) = (Options::default(), monitor(1));
        let grid = Grid::new(&opts, &screen);
        let [w, h] = grid.cell;
        let half = client("0x1", 2, [960., 40.], [960., 1040.]);
        let [x, y, width, height] = grid.window(&screen, &half).unwrap();
        assert!((x - (w + SPACING + w / 2.)).abs() < 1., "{x}");
        assert_eq!(y, 0.);
        assert!((width - w / 2.).abs() < 1. && (height - h).abs() < 1.);
        // Partly off the screen: it stays in its workspace.
        let off = client("0x2", 1, [1800., 900.], [900., 900.]);
        let [x, y, width, height] = grid.window(&screen, &off).unwrap();
        assert!(x + width <= w + 0.01 && y + height <= h + 0.01);
        assert_eq!(grid.at([w + SPACING + 3., 5.]), Some(2));
        assert_eq!(grid.at([w + 2., 5.]), None, "between two");
    }

    pub(crate) struct Shown(pub Panel);

    impl App for Shown {
        type Message = Message;
        type Window = OverviewWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &OverviewWindow) {
            self.0.sync_overview(ui);
        }
    }

    #[test]
    fn it_shows_and_moves_windows() {
        let mut panel = crate::tests::panel();
        let _ = panel.update_view(super::super::Event::Toggle(View::Overview));
        let mut ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        ui.send(event(Event::Loaded(
            vec![monitor(1)],
            vec![
                client("0x0", 1, [8., 48.], [950., 1024.]),
                client("0x1", 1, [964., 48.], [948., 1024.]),
                client("0x2", 3, [300., 200.], [900., 600.]),
            ],
        )));
        ui.window.invoke_opening();
        settle();
        ui.shot("overview", 1920., 800.);
        assert!(ui.shows("Window 0x2 [kitty]"));
        // Dropped on the second workspace; a click on another one goes there.
        ui.send(event(Event::Drop("0x0".into(), [400., 20.], [300., 0.])));
        ui.click("3");
        assert!(!ui.app.0.views.is_open(View::Overview));
    }
}
