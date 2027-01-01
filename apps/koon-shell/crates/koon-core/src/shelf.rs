//! The apps on the dock and on the Waffle bar: the pinned ones, then those
//! that run, each with its windows.

mod ignore;

use std::borrow::Borrow;
use std::collections::HashMap;

pub use ignore::Pattern;

use crate::desktop::DesktopEntry;
use crate::impulse::Options;
use crate::toplevel::Toplevel;

/// `E` is how the program keeps its desktop entries.
#[derive(Debug, Clone)]
pub struct App<E> {
    /// Of its desktop entry (`kitty.desktop`), or what its windows say when
    /// there is none.
    pub id: String,
    pub entry: Option<E>,
    pub pinned: bool,
    pub windows: Vec<Toplevel>,
}

impl<E: Borrow<DesktopEntry>> App<E> {
    pub fn name(&self) -> &str {
        let entry = self.entry.as_ref();
        entry.map_or(&self.id, |entry| &entry.borrow().name)
    }

    /// The name of its icon.
    pub fn icon(&self) -> &str {
        match &self.entry {
            Some(entry) => entry.borrow().icon.as_deref().unwrap_or_default(),
            None => &self.id,
        }
    }

    pub fn is_active(&self) -> bool {
        self.windows.iter().any(|w| w.activated)
    }

    /// What its windows call themselves.
    pub fn classes(&self) -> Vec<String> {
        self.windows.iter().map(|w| w.app_id.clone()).collect()
    }

    fn owns(&self, app_id: &str) -> bool {
        match &self.entry {
            Some(entry) => entry.borrow().matches_app_id(app_id),
            None => self.id == app_id,
        }
    }
}

pub struct Shelf<E> {
    pub apps: Vec<App<E>>,
    /// Of apps, for as long as the program runs: what is drawn for one stays
    /// with it while others come and go.
    numbers: HashMap<String, i32>,
    ignored: Vec<Pattern>,
}

impl<E> Default for Shelf<E> {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            numbers: HashMap::new(),
            ignored: Vec::new(),
        }
    }
}

impl<E: Borrow<DesktopEntry> + Clone> Shelf<E> {
    /// Takes over which apps have no place.
    pub fn configure(&mut self, options: &Options) {
        let pattern = |text: &str| {
            let pattern = Pattern::new(text);
            if pattern.is_none() {
                log::warn!("dock.ignoredAppRegexes: {text:?} is not understood");
            }
            pattern
        };
        let all = options.strings("dock.ignoredAppRegexes");
        self.ignored = all.filter_map(pattern).collect();
    }

    pub fn collect(&mut self, entries: &[E], pins: &[String], windows: &[Toplevel]) {
        let entry = |fits: &dyn Fn(&DesktopEntry) -> bool| {
            let found = entries.iter().find(|e| fits((*e).borrow()));
            found.cloned()
        };
        let pinned = pins.iter().filter_map(|id| {
            Some(App {
                id: id.clone(),
                entry: Some(entry(&|e| e.id == *id)?),
                pinned: true,
                windows: Vec::new(),
            })
        });
        let mut apps: Vec<App<E>> = pinned.collect();
        for window in windows {
            if self.ignored.iter().any(|p| p.matches(&window.app_id)) {
                continue;
            }
            // A pinned app comes first when several entries would do.
            let known = apps.iter().position(|app| app.owns(&window.app_id));
            let at = known.unwrap_or_else(|| {
                let entry = entry(&|e| e.matches_app_id(&window.app_id));
                let id = entry.as_ref().map(|e| e.borrow().id.clone());
                apps.push(App {
                    id: id.unwrap_or_else(|| window.app_id.clone()),
                    entry,
                    pinned: false,
                    windows: Vec::new(),
                });
                apps.len() - 1
            });
            apps[at].windows.push(window.clone());
        }
        for app in &apps {
            let next = self.numbers.len() as i32;
            self.numbers.entry(app.id.clone()).or_insert(next);
        }
        self.apps = apps;
    }

    /// The number of one of the apps.
    pub fn number(&self, id: &str) -> i32 {
        self.numbers[id]
    }

    pub fn app(&self, number: i32) -> Option<&App<E>> {
        let apps = self.apps.iter();
        apps.into_iter()
            .find(|app| self.numbers.get(&app.id) == Some(&number))
    }
}
