//! The corners of the screens: they make them look round, and those beside the
//! bar open the sidebars.

use crate::desktop::Screen;
use crate::*;

/// The radius of the corners.
const SIZE: u32 = 23;

#[derive(Debug, Clone, Copy)]
pub enum Event {
    /// Of the right side, else of the left.
    Open(bool),
    Scrolled {
        right: bool,
        up: bool,
    },
}

/// A corner: at the right, at the bottom.
type Corner = (bool, bool);
const CORNERS: [Corner; 4] = [(false, false), (true, false), (false, true), (true, true)];

impl Panel {
    pub fn update_corner(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Open(right) => self.update_view(views::Event::Toggle(if right {
                View::SidebarRight
            } else {
                View::SidebarLeft
            })),
            Event::Scrolled { right, up } => self.run_command(match (right, up) {
                (true, true) => Command::VolumeUp,
                (true, false) => Command::VolumeDown,
                (false, true) => Command::BrightnessUp,
                (false, false) => Command::BrightnessDown,
            }),
        }
    }

    /// Whether the corner is drawn, and the size of the part that opens the
    /// sidebar.
    fn corner(&self, screen: &Screen, (_, bottom): Corner) -> (bool, Option<(u32, u32)>) {
        let o = &self.config.impulse;
        let fullscreen = self.desktop.is_fullscreen(&screen.name);
        let round = match o.number("appearance.fakeScreenRounding") as i64 {
            1 => true,
            2 => !fullscreen,
            _ => false,
        };
        let key = |name: &str| format!("sidebar.cornerOpen.{name}");
        let opens = !o.waffle()
            && o.enabled(&key("enable"))
            && !fullscreen
            && o.enabled(&key("bottom")) == bottom;
        let side = |name: &str, most: i32| {
            o.number(&key(name)).clamp(1., f64::from(most / 2).max(1.)) as u32
        };
        let region = opens.then(|| {
            (
                side("cornerRegionWidth", screen.size.0),
                side("cornerRegionHeight", screen.size.1),
            )
        });
        (round && !o.waffle(), region)
    }

    fn sync_corner(&self, ui: &CornerWindow, screen: &Screen, corner: Corner) {
        apply_look(ui, &self.look);
        let o = &self.config.impulse;
        let on = |name: &str| o.enabled(&format!("sidebar.cornerOpen.{name}"));
        let (round, region) = self.corner(screen, corner);
        ui.set_right(corner.0);
        ui.set_bottom(corner.1);
        ui.set_round(round);
        ui.set_opens(region.is_some());
        let (width, height) = region.unwrap_or_default();
        ui.set_region_width(width as f32);
        ui.set_region_height(height as f32);
        ui.set_clickless(on("clickless"));
        ui.set_clickless_end(on("clicklessCornerEnd"));
        ui.set_scrolls(on("valueScroll"));
        ui.set_visualize(on("visualize"));
        let offset = o.number("sidebar.cornerOpen.clicklessCornerVerticalOffset");
        ui.set_end_offset(offset as f32);
    }
}

fn window(dispatch: &Dispatch<Message>, right: bool) -> Result<CornerWindow, PlatformError> {
    let ui = CornerWindow::new()?;
    connect!(ui, dispatch, {
        on_open() => Message::Corner(Event::Open(right)),
        on_scrolled(up) => Message::Corner(Event::Scrolled { right, up }),
    });
    Ok(ui)
}

/// Four small windows on each screen.
pub struct Corners {
    windows: Vec<(Screen, Corner, LayerWindow<CornerWindow>)>,
}

impl Corners {
    pub fn new() -> Self {
        Self {
            windows: Vec::new(),
        }
    }

    pub fn sync(&mut self, shell: &Shell, dispatch: &Dispatch<Message>, panel: &Panel) {
        let screens = &panel.desktop.screens;
        self.windows.retain(|(screen, ..)| screens.contains(screen));
        for screen in screens {
            if self.windows.iter().any(|(known, ..)| known == screen) {
                continue;
            }
            for corner in CORNERS {
                let (right, bottom) = corner;
                let side = if right { Anchor::RIGHT } else { Anchor::LEFT };
                let edge = if bottom { Anchor::BOTTOM } else { Anchor::TOP };
                let options = LayerOptions {
                    layer: Layer::Overlay,
                    anchor: side | edge,
                    exclusive_zone: -1,
                    output: OutputChoice::Named(screen.name.clone()),
                    ..LayerOptions::new("koon-corners")
                };
                match shell.layer(options, || window(dispatch, right)) {
                    Ok(window) => self.windows.push((screen.clone(), corner, window)),
                    Err(err) => log::error!("no corners on {}: {err}", screen.name),
                }
            }
        }
        // Some screens have a column that is never lit.
        let o = &panel.config.impulse;
        let beyond = -i32::from(o.enabled("interactions.deadPixelWorkaround.enable"));
        for (screen, corner, window) in &self.windows {
            let (round, region) = panel.corner(screen, *corner);
            let (width, height) = region.unwrap_or_default();
            window.update(|options| {
                let (w, h) = (width.max(SIZE), height.max(SIZE));
                options.width = Length::Px(w);
                options.height = Length::Px(h);
                options.margin.right = if corner.0 { beyond } else { 0 };
                options.margin.bottom = if corner.1 { beyond } else { 0 };
                options.input = InputRegion::Only(if region.is_some() {
                    vec![koon_wayland::Rect {
                        x: if corner.0 { (w - width) as i32 } else { 0 },
                        y: if corner.1 { (h - height) as i32 } else { 0 },
                        width: width as i32,
                        height: height as i32,
                    }]
                } else {
                    Vec::new()
                });
            });
            present(
                window,
                round || region.is_some(),
                |ui| panel.sync_corner(ui, screen, *corner),
                |_| {},
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_corners_follow_their_options() {
        let screen = Screen {
            name: "DP-1".into(),
            size: (1280, 720),
            pixels: (1280, 720),
        };
        let mut panel = crate::tests::panel();
        assert_eq!(
            panel.corner(&screen, (false, false)),
            (true, Some((250, 5)))
        );
        assert_eq!(panel.corner(&screen, (true, true)), (true, None));
        let _ = panel.update(Message::Desktop(desktop::Event::States(vec![
            koon_core::hyprland::screens::Screen {
                name: "DP-1".into(),
                fullscreen: true,
                ..Default::default()
            },
        ])));
        assert_eq!(panel.corner(&screen, (false, false)), (false, None));
        let key = "appearance.fakeScreenRounding";
        panel.config.impulse = panel.config.impulse.with(key, json!(1));
        assert_eq!(panel.corner(&screen, (false, false)), (true, None));
    }
}
