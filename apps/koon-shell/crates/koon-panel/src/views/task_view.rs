//! The overview as the Waffle family has it. What is in it and what can be done
//! with it is that of [`super::overview`].

use koon_core::connect;
use koon_core::hyprland::ipc::{Client, Monitor};
use koon_core::locale::text;
use koon_core::ui::refreshed;
use koon_m3::Dispatch;
use slint::PlatformError;

use super::overview::{Event, event};
use super::waffle;
use crate::{Message, Panel, TaskDesk, TaskThumb, TaskViewWindow, TaskWindow, apply_look};

/// A window is never shown larger.
pub const LARGEST: (f32, f32) = (738., 290.);
const TITLE: f32 = 38.;
const SPACING: f32 = 25.;
const PADDING: f32 = 52.;
/// The strip with the desktops and the gaps around it.
const STRIP: f32 = 190.;
const DESK: f32 = 244.;
pub const THUMB: f32 = 124.;

pub fn window(dispatch: &Dispatch<Message>) -> Result<TaskViewWindow, PlatformError> {
    let ui = TaskViewWindow::new()?;
    connect!(ui, dispatch, {
        on_leave() => Message::View(super::Event::Close),
        on_chosen(id) => event(Event::Choose(id.into())),
        on_window_chosen(address) => event(Event::Focus(address.into())),
        on_window_closed(address) => event(Event::CloseWindow(address.into())),
        on_window_pinned(address) => event(Event::Pin(address.into())),
        on_window_dropped(address, x, y) => event(Event::Drop(
            address.into(),
            [x.into(), y.into()],
            [0., 0.],
        )),
    });
    Ok(ui)
}

/// Places pictures of these sizes in rows in the middle of `room`. All become
/// smaller if they would not fit.
fn arrange(sizes: &[(f32, f32)], room: (f32, f32)) -> Vec<[f32; 4]> {
    let mut scale = 1_f32;
    loop {
        let sizes = sizes
            .iter()
            .map(|(w, h)| ((w * scale).round().max(120.), (h * scale).round().max(1.)));
        let mut rows: Vec<Vec<(f32, f32)>> = Vec::new();
        let mut taken = 0.;
        for size in sizes {
            match rows.last_mut() {
                Some(row) if taken + SPACING + size.0 <= room.0 => {
                    taken += SPACING + size.0;
                    row.push(size);
                }
                _ => {
                    taken = size.0;
                    rows.push(vec![size]);
                }
            }
        }
        let high = |row: &Vec<(f32, f32)>| row.iter().fold(0., |most: f32, s| most.max(s.1));
        let gaps = SPACING * rows.len().saturating_sub(1) as f32;
        let height: f32 = rows.iter().map(|row| high(row) + TITLE).sum::<f32>() + gaps;
        if height > room.1 && scale > 0.1 {
            scale *= 0.9;
            continue;
        }
        let mut y = ((room.1 - height) / 2.).max(0.);
        let mut places = Vec::new();
        for row in &rows {
            let gaps = SPACING * (row.len() - 1) as f32;
            let width = row.iter().map(|size| size.0).sum::<f32>() + gaps;
            let mut x = ((room.0 - width) / 2.).max(0.);
            for (w, h) in row {
                places.push([x.round(), (y + TITLE).round(), *w, *h]);
                x += w + SPACING;
            }
            y += high(row) + TITLE + SPACING;
        }
        return places;
    }
}

/// The desktops with a window and the one in use, then a new one.
fn desks(monitor: &Monitor, clients: &[Client]) -> Vec<i64> {
    let usual = |id: &i64| (1..=1000).contains(id);
    let here = clients.iter().filter(|c| c.monitor == monitor.id);
    let mut ids: Vec<i64> = here.map(|c| c.workspace.id).filter(usual).collect();
    ids.extend(Some(monitor.active_workspace.id).filter(usual));
    ids.sort_unstable();
    ids.dedup();
    // Also those on the other screens are taken.
    let all = clients.iter().map(|c| c.workspace.id).filter(usual);
    let last = all.chain(ids.last().copied()).max().unwrap_or(0);
    ids.push(last + 1);
    ids
}

/// The strip of desktops of a screen.
struct Strip {
    ids: Vec<i64>,
    width: f32,
    left: f32,
    /// Of the picture of a desktop.
    thumb: (f32, f32),
}

impl Strip {
    fn new(monitor: &Monitor, clients: &[Client]) -> Self {
        let ids = desks(monitor, clients);
        let (width, height) = monitor.size();
        let count = ids.len() as f32;
        let one = DESK.min((width as f32 - 32.) / count).max(48.);
        let thumb = (THUMB * width as f32 / height.max(1.) as f32).min(one - 16.);
        Self {
            width: one,
            left: ((width as f32 - one * count) / 2.).max(16.),
            thumb: (
                thumb,
                THUMB.min(thumb * height as f32 / width.max(1.) as f32),
            ),
            ids,
        }
    }

    fn x(&self, i: usize) -> f32 {
        self.left + i as f32 * self.width
    }
}

/// The desktop at a point of the screen.
pub fn desk_at(monitor: &Monitor, clients: &[Client], [x, y]: [f64; 2]) -> Option<i64> {
    let strip = Strip::new(monitor, clients);
    if y < monitor.size().1 - f64::from(STRIP) {
        return None;
    }
    let at = (x as f32 - strip.left) / strip.width;
    strip
        .ids
        .get(usize::try_from(at.floor() as i64).ok()?)
        .copied()
}

impl Panel {
    pub fn sync_task_view(&self, ui: &TaskViewWindow) {
        apply_look(ui, &self.look);
        waffle::fill(ui);
        let overview = &self.views.overview;
        let monitor = &overview.monitor;
        let scale = slint::ComponentHandle::window(ui).scale_factor();
        let strip = Strip::new(monitor, &overview.clients);
        ui.set_desk_width(strip.width);
        ui.set_thumb_width(strip.thumb.0);
        ui.set_thumb_height(strip.thumb.1);
        ui.set_wallpaper(overview.wallpaper());

        let active = monitor.active_workspace.id;
        let here = overview.clients.iter();
        let mut here: Vec<&Client> = here
            .filter(|c| c.mapped && c.monitor == monitor.id)
            .collect();
        // The one used last comes first.
        here.sort_by_key(|c| c.focus_history);
        let shown: Vec<&Client> = here
            .iter()
            .filter(|c| c.workspace.id == active)
            .copied()
            .collect();
        let sizes: Vec<_> = shown
            .iter()
            .map(|c| koon_core::hyprland::capture::fit(c, LARGEST))
            .collect();
        let (width, height) = monitor.size();
        let room = (
            width as f32 - 2. * PADDING,
            height as f32 - STRIP - 2. * PADDING,
        );
        let icon = |client: &Client, size| {
            let name = self.programs.window_icon(&client.class);
            self.programs.icon(name, size, scale)
        };
        let places = arrange(&sizes, room);
        let windows = shown
            .iter()
            .zip(places)
            .map(|(client, [x, y, w, h])| TaskWindow {
                address: client.address.as_str().into(),
                title: client.title.as_str().into(),
                icon: icon(client, 48.),
                picture: overview.picture(client),
                x: x + PADDING,
                y: y + PADDING,
                width: w,
                height: h,
                floating: client.floating,
                pinned: client.pinned,
            });
        ui.set_windows(refreshed(ui.get_windows(), windows.collect()));

        let last = strip.ids.len() - 1;
        let desks = strip.ids.iter().enumerate().map(|(i, id)| TaskDesk {
            id: *id as i32,
            name: if i == last {
                text("New desktop", "Yeni masaüstü").into()
            } else {
                format!("{} {id}", text("Desktop", "Masaüstü")).into()
            },
            active: *id == active,
            fresh: i == last,
            x: strip.x(i),
        });
        ui.set_desks(refreshed(ui.get_desks(), desks.collect()));

        // What floats lies on the others, and the one used last on top.
        here.sort_by_key(|c| (c.floating, std::cmp::Reverse(c.focus_history)));
        let factor = strip.thumb.0 / (width as f32).max(1.);
        let thumbs = here.iter().filter_map(|client| {
            let desk = strip.ids.iter().position(|id| *id == client.workspace.id)?;
            let left = strip.x(desk) + (strip.width - strip.thumb.0) / 2.;
            // What is beyond the screen is not shown.
            let along = |i: usize, corner: f64, most: f32| {
                let from = ((client.at[i] - corner) as f32 * factor).clamp(0., most - 4.);
                let long = (client.size[i] as f32 * factor).min(most - from);
                (from, long.max(4.))
            };
            let (x, w) = along(0, monitor.x, strip.thumb.0);
            let (y, h) = along(1, monitor.y, strip.thumb.1);
            Some(TaskThumb {
                picture: overview.small(client),
                icon: icon(client, 24.),
                x: left + x,
                y,
                width: w,
                height: h,
            })
        });
        ui.set_thumbs(refreshed(ui.get_thumbs(), thumbs.collect()));
    }
}

#[cfg(test)]
mod tests {
    use koon_core::hyprland::ipc::WorkspaceRef;
    use koon_m3::testing::Ui;
    use koon_m3::{App, Task};
    use koon_theme::testing::settle;

    use super::super::View;
    use super::super::overview::Shot;
    use super::*;

    struct Shown(Panel);

    impl App for Shown {
        type Message = Message;
        type Window = TaskViewWindow;
        fn update(&mut self, message: Message) -> Task<Message> {
            self.0.update(message)
        }
        fn sync(&self, ui: &TaskViewWindow) {
            self.0.sync_task_view(ui);
        }
    }

    fn monitor() -> Monitor {
        Monitor {
            name: "DP-1".into(),
            width: 1920.,
            height: 1080.,
            scale: 1.,
            focused: true,
            active_workspace: WorkspaceRef {
                id: 2,
                name: "2".into(),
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
            title: format!("Window {address}"),
            ..Client::default()
        }
    }

    #[test]
    fn windows_are_in_rows_that_fit() {
        let room = (1816., 786.);
        let places = arrange(&[(500., 290.); 9], room);
        let inside =
            |[x, y, w, h]: &[f32; 4]| *x >= 0. && *y >= TITLE && x + w <= room.0 && y + h <= room.1;
        assert!(places.iter().all(inside), "{places:?}");
        let [one] = arrange(&[(500., 290.)], room)[..] else {
            panic!("one place")
        };
        assert_eq!(one, [658., 267., 500., 290.]);
        assert!(arrange(&[], room).is_empty());
    }

    #[test]
    fn a_window_goes_to_the_desktop_it_is_let_go_on() {
        let mut panel = crate::tests::waffle();
        let _ = panel.update_view(super::super::Event::Toggle(View::Overview));
        let mut ui = Ui::new(Shown(panel), |_, dispatch| window(&dispatch));
        let clients = vec![
            client("0x1", 2, [8., 8.], [950., 1016.]),
            client("0x2", 2, [964., 8.], [948., 1016.]),
            client("0x3", 5, [300., 200.], [900., 600.]),
        ];
        ui.send(event(Event::Loaded(vec![monitor()], clients.clone())));
        let color = |w: u32, h: u32, c: [u8; 4]| {
            koon_core::pictures::Pixels::clone_from_slice(&c.repeat((w * h) as usize), w, h)
        };
        ui.send(event(Event::Shot(Shot {
            address: "0x1".into(),
            large: color(271, 290, [60, 90, 160, 255]),
            small: color(109, 116, [60, 90, 160, 255]),
        })));
        ui.window.invoke_opening();
        settle();
        ui.shot("task-view", 1920., 1080.);
        assert!(ui.can_click("Window 0x1") && !ui.can_click("Window 0x3"));
        assert!(ui.can_click("Desktop 5") && ui.can_click("New desktop"));
        let at = |x| desk_at(&monitor(), &clients, [x, 1000.]);
        assert_eq!((at(800.), at(960.), at(1200.)), (Some(2), Some(5), Some(6)));
        assert_eq!(desk_at(&monitor(), &clients, [960., 400.]), None);
        ui.click("New desktop");
        assert!(!ui.app.0.views.is_open(View::Overview));
    }
}
