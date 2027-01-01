//! The installed programs, for the start menu, the bar and the task view of
//! the Waffle family, and their icons. They are read when they are first
//! needed and kept from then on.

use std::collections::{HashMap, HashSet};

use koon_core::desktop::DesktopEntry;
use koon_core::dock_pins;
use koon_core::finder::{self, Found, Library};
use koon_core::pictures::{self, Pixels, Scalable};
use koon_core::users::{self, UserAccount};
use koon_m3::Task;
use slint::Image;

use crate::views::{blocking, quietly};
use crate::{Message, Panel};

/// Of an icon, for 64 logical pixels at most.
const ICON: u32 = 96;
const AVATAR: u32 = 58;

#[derive(Debug, Clone)]
pub enum Event {
    /// What is on the bar, and the rest.
    Loaded(Vec<String>, Box<(Library, Option<UserAccount>)>),
    Found(Box<Found>),
    Pins(Vec<String>),
    Icons(Vec<(String, Pixels)>),
    Avatar(Option<Pixels>),
}

#[derive(Default)]
pub struct Programs {
    pub library: Library,
    /// The desktop ids on the bar.
    pub pins: Vec<String>,
    pub user: Option<UserAccount>,
    avatar: Option<Scalable>,
    icons: HashMap<String, Scalable>,
    asked: HashSet<String>,
    loading: bool,
}

fn event(event: Event) -> Message {
    Message::Programs(event)
}

impl Programs {
    /// The icon with this name, or nothing while it is not there.
    pub fn icon(&self, name: &str, size: f32, scale: f32) -> Image {
        let icon = self.icons.get(name);
        icon.map_or_else(Image::default, |icon| icon.at(size, scale))
    }

    pub fn scalable(&self, name: &str) -> Option<&Scalable> {
        self.icons.get(name)
    }

    pub fn avatar(&self, size: f32, scale: f32) -> Image {
        let avatar = self.avatar.as_ref();
        avatar.map_or_else(Image::default, |avatar| avatar.at(size, scale))
    }

    /// The program that a window with this class belongs to. One on the bar
    /// comes first when several would do.
    pub fn of_window(&self, class: &str) -> Option<&DesktopEntry> {
        let pins = self.pins.iter().filter_map(|id| self.library.app(id));
        let mut all = pins.chain(&self.library.apps);
        all.find(|app| app.matches_app_id(class))
    }

    /// The name of the icon for a window.
    pub fn window_icon<'a>(&'a self, class: &'a str) -> &'a str {
        let icon = self.of_window(class).and_then(|app| app.icon.as_deref());
        icon.unwrap_or(class)
    }

    /// Reads the icons that were not asked for yet.
    fn read(&mut self, names: impl Iterator<Item = String>) -> Task<Message> {
        let new: Vec<String> = names
            .filter(|name| !name.is_empty() && self.asked.insert(name.clone()))
            .collect();
        if new.is_empty() {
            return Task::none();
        }
        Task::run(pictures::read_icons(new, ICON), |icons| {
            event(Event::Icons(icons))
        })
    }

    fn read_all(&mut self) -> Task<Message> {
        let apps = self.library.browse().into_iter();
        let icons = |app: &DesktopEntry| {
            let actions = app.actions.iter().map(|action| action.icon.clone());
            let icons = [app.icon.clone()].into_iter().chain(actions).flatten();
            icons.collect::<Vec<_>>()
        };
        let names: Vec<String> = apps.flat_map(icons).collect();
        self.read(names.into_iter())
    }
}

impl Panel {
    /// Has the programs read.
    pub fn follow_programs(&mut self) -> Task<Message> {
        let options = self.config.impulse.clone();
        if self.programs.library.stamp != 0 {
            let apps = self.programs.library.apps.iter();
            let ids: HashSet<String> = apps.map(|app| app.id.clone()).collect();
            let load = move || dock_pins::load(&options, |id| ids.contains(id));
            return Task::perform(blocking(load), |pins| {
                event(Event::Pins(pins.unwrap_or_default()))
            });
        }
        if std::mem::replace(&mut self.programs.loading, true) {
            return Task::none();
        }
        let load = move || {
            let library = Library::load();
            let installed = |id: &str| library.app(id).is_some();
            let pins = dock_pins::load(&options, installed);
            (pins, Box::new((library, users::current_user())))
        };
        Task::perform(blocking(load), |loaded| match loaded {
            Some((pins, loaded)) => event(Event::Loaded(pins, loaded)),
            None => Message::Finished,
        })
    }

    /// Looks for programs that came or went, and what was copied meanwhile.
    pub fn look_for_programs(&self) -> Task<Message> {
        let options = self.config.impulse.clone();
        let look = finder::look_around(self.programs.library.stamp, options);
        Task::perform(look, |found| event(Event::Found(Box::new(found))))
    }

    pub fn update_programs(&mut self, message: Event) -> Task<Message> {
        let programs = &mut self.programs;
        match message {
            Event::Loaded(pins, loaded) => {
                let (library, user) = *loaded;
                programs.library = library;
                programs.pins = pins;
                let avatar = user.as_ref().and_then(|user| user.avatar.clone());
                programs.user = user;
                let avatar = avatar.map(|path| {
                    Task::perform(pictures::avatar(path, AVATAR), |picture| {
                        event(Event::Avatar(picture))
                    })
                });
                let icons = programs.read_all();
                self.gather_tasks();
                // Those without a program have an icon of their own, perhaps.
                let windows = self.read_window_icons();
                let avatar = avatar.unwrap_or_else(Task::none);
                Task::batch([avatar, icons, windows, self.refresh_hits()])
            }
            Event::Found(found) => {
                let icons = if programs.library.take(*found) {
                    programs.read_all()
                } else {
                    Task::none()
                };
                self.gather_tasks();
                Task::batch([icons, self.refresh_hits()])
            }
            Event::Pins(pins) => {
                programs.pins = pins;
                self.gather_tasks();
                Task::none()
            }
            Event::Icons(icons) => {
                let icons = icons.into_iter();
                let icons = icons.map(|(name, icon)| (name, Scalable::new(&icon)));
                programs.icons.extend(icons);
                Task::none()
            }
            Event::Avatar(picture) => {
                programs.avatar = picture.as_ref().map(Scalable::new);
                Task::none()
            }
        }
    }

    /// The icons of windows, once the programs are known.
    pub fn read_window_icons(&mut self) -> Task<Message> {
        // The overview of the other family reads them when it opens.
        if self.programs.library.stamp == 0 || !self.config.impulse.waffle() {
            return Task::none();
        }
        let programs = &self.programs;
        let names = self.windows.iter();
        let names = names.map(|window| programs.window_icon(&window.app_id).to_owned());
        let names: Vec<String> = names.collect();
        self.programs.read(names.into_iter())
    }

    /// Puts a program on the bar, or takes it off.
    pub fn toggle_pin(&mut self, id: &str) -> Task<Message> {
        let pins = &mut self.programs.pins;
        if pins.iter().any(|pin| pin == id) {
            pins.retain(|pin| pin != id);
        } else {
            pins.push(id.to_owned());
        }
        let pins = pins.clone();
        self.gather_tasks();
        quietly(async move {
            let save = blocking(move || dock_pins::save(&pins)).await;
            save.ok_or("panicked")?.map_err(|err| err.to_string())?;
            koon_core::dbus::shell::emit_reload().await
        })
    }
}
