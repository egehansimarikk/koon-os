//! On-demand surfaces share one overlay, one Wayland input grab and one
//! generation counter. Old asynchronous replies cannot reopen a closed page.
use super::*;
use chrono::{Datelike, Timelike};
use koon_core::{desktop, impulse::Options, launch, pictures, services};
use std::path::PathBuf;

pub const VIEWS: [&str; 18] = [
    "overview",
    "sidebar-left",
    "sidebar-right",
    "cheatsheet",
    "media",
    "session",
    "osk",
    "calendar",
    "todo",
    "pomodoro",
    "start",
    "action-center",
    "translate",
    "assistant",
    "wallpaper-selector",
    "crosshair",
    "image",
    "tools",
];

#[derive(Clone, Debug)]
pub enum Action {
    View(String),
    Run(String),
    Workspace(u32),
    Window(u32),
    App(usize),
    Timer(u64),
    Delete(usize),
    Key(String),
    Power(SessionAction),
    Confirm(SessionAction),
    Toggle(String),
    ScreenText,
    PickColor,
    Translate(String),
    Choose(String),
    Copy(String),
    Switch,
    None,
}

#[derive(Default)]
pub struct Deck {
    pub view: String,
    pub media: String,
    pub resources: String,
    pub weather: String,
    detail: String,
    filter: String,
    generation: u64,
    items: Vec<(TileInfo, Action)>,
    icons: std::collections::HashMap<usize, slint::Image>,
    apps: Vec<desktop::DesktopEntry>,
    preview: slint::Image,
    columns: i32,
    title: String,
    pub control: Option<toplevel::ToplevelControl>,
    timer: Option<Instant>,
    timer_id: u64,
    focus_timer: bool,
    cycles: u32,
    levels: [Option<u8>; 3],
    pub samples: Option<Job>,
    pub forecast: Option<Job>,
}

#[derive(Clone, Debug)]
pub enum Loaded {
    Apps(Vec<desktop::DesktopEntry>),
    Todos(Vec<String>),
    Keys(Vec<koon_core::keybinds::Keybind>),
    Image(Option<Pixels>),
    Wallpapers(Vec<(String, Pixels)>),
    Answer(String),
}
#[derive(Clone, Debug)]
pub enum Event {
    Open(String),
    Close,
    Filter(String),
    Submit(String),
    Pick(usize),
    Action(Action),
    Levels(u64, [Option<u8>; 3]),
    Level(usize, u8),
    Icons(u64, Vec<(usize, Pixels)>),
    Ocr(u64, Result<String, String>),
    Loaded(u64, Result<Loaded, String>),
    Elapsed(u64),
    Track(String),
    Stats(String),
    Weather(String),
}

pub fn window(dispatch: &Dispatch<Message>) -> Result<DeckWindow, PlatformError> {
    let ui = DeckWindow::new()?;
    connect!(ui,dispatch,{
        on_level(i,v)=>Message::Deck(Event::Level(i as usize,v as u8)),
        on_select(i)=>Message::Deck(Event::Pick(i as usize)),
        on_close_request()=>Message::Deck(Event::Close),
        on_filter(text)=>Message::Deck(Event::Filter(text.into())),
        on_submit(text)=>Message::Deck(Event::Submit(text.into())),
    });
    Ok(ui)
}

fn load(view: &str, o: &Options) -> Result<Loaded, String> {
    match view {
        "start" => Ok(Loaded::Apps(desktop::load_all())),
        "todo" => services::todos(None)
            .map(Loaded::Todos)
            .map_err(|e| e.to_string()),
        "cheatsheet" => std::fs::read_to_string(koon_core::hyprland::ini_path())
            .map(|s| Loaded::Keys(koon_core::keybinds::parse(&s)))
            .map_err(|e| e.to_string()),
        "image" => Ok(Loaded::Image(
            pictures::read(std::path::Path::new(
                o.text("overlay.floatingImage.imageSource"),
            ))
            .and_then(|p| pictures::middle(&p, 1200)),
        )),
        "wallpaper-selector" => {
            let mut found = Vec::new();
            let mut dirs = vec![PathBuf::from("/usr/share/wallpapers")];
            if let Some(home) = std::env::var_os("HOME") {
                dirs.push(PathBuf::from(home).join("Pictures/Wallpapers"));
            }
            while let Some(dir) = dirs.pop() {
                let Ok(files) = std::fs::read_dir(dir) else {
                    continue;
                };
                for entry in files.flatten() {
                    let path = entry.path();
                    let Ok(kind) = entry.file_type() else {
                        continue;
                    };
                    if kind.is_dir() {
                        dirs.push(path);
                        continue;
                    }
                    if !kind.is_file()
                        || !matches!(
                            path.extension().and_then(|s| s.to_str()),
                            Some("png" | "jpg" | "webp" | "jpeg")
                        )
                    {
                        continue;
                    }
                    if let Some(p) = pictures::read(&path) {
                        found.push((
                            path.to_string_lossy().into_owned(),
                            pictures::cover(&p, 64, 64),
                        ));
                    }
                }
            }
            Ok(Loaded::Wallpapers(found))
        }
        _ => Err("Unknown view".into()),
    }
}

impl Deck {
    fn push(&mut self, label: &str, detail: &str, action: Action) {
        self.items.push((
            TileInfo {
                label: label.into(),
                detail: detail.into(),
                ..Default::default()
            },
            action,
        ));
    }
    fn view_link(&mut self, label: &str, name: &str) {
        self.push(label, "", Action::View(name.into()));
    }
    fn command(&mut self, label: &str, command: &str) {
        self.push(label, "", Action::Run(command.into()));
    }
    fn apps(&mut self, o: &Options) {
        let mut results = desktop::search(&self.apps, &self.filter);
        let pins: Vec<_> = o.strings("launcher.pinnedApps").collect();
        if self.filter.is_empty() {
            results.sort_by_key(|&i| {
                pins.iter()
                    .position(|&id| self.apps[i].stem() == id)
                    .unwrap_or(usize::MAX)
            });
        }
        self.items = results
            .into_iter()
            .map(|i| {
                let app = &self.apps[i];
                (
                    TileInfo {
                        label: app.name.as_str().into(),
                        active: pins.contains(&app.stem()),
                        image: self.icons.get(&i).cloned().unwrap_or_default(),
                        ..Default::default()
                    },
                    Action::App(i),
                )
            })
            .collect();
        self.view_link("All applications", "launcher");
        self.view_link("Power", "session");
    }
    fn answer(&mut self, r: Result<Loaded, String>, o: &Options) {
        self.detail.clear();
        match r {
            Err(e) => self.detail = e,
            Ok(Loaded::Answer(text)) => {
                self.detail = text.clone();
                self.items.clear();
                self.push("Copy reply", "", Action::Copy(text));
            }
            Ok(Loaded::Apps(apps)) => {
                self.apps = apps;
                self.apps(o);
            }
            Ok(Loaded::Keys(keys)) => {
                for k in keys {
                    let key = k.pretty_key().replace(
                        "Super",
                        if o.enabled("cheatsheet.useMacSymbol") {
                            "⌘"
                        } else if o.changed("cheatsheet.superKey") {
                            o.text("cheatsheet.superKey")
                        } else {
                            "Super"
                        },
                    );
                    let mut key = key;
                    if o.enabled("cheatsheet.splitButtons") {
                        key = key.replace('+', "  ·  ");
                    }
                    if o.enabled("cheatsheet.useMouseSymbol") {
                        key = key.replace("Mouse", "🖱");
                    }
                    if o.enabled("cheatsheet.useFnSymbol") {
                        key = key.replace("Fn", "ƒ");
                    }
                    self.push(&key, &k.action, Action::None);
                }
                self.command("Edit shortcuts", "koon-settings --page shortcuts");
            }
            Ok(Loaded::Todos(list)) => {
                self.items.clear();
                for (n, item) in list.into_iter().enumerate() {
                    self.push(&item, "Mark complete", Action::Delete(n));
                }
            }
            Ok(Loaded::Image(Some(p))) => self.preview = pictures::image(p),
            Ok(Loaded::Image(None)) => self.detail = "Choose a local image in Interface".into(),
            Ok(Loaded::Wallpapers(images)) => {
                self.command("Browse…", "koon-wall");
                for (path, p) in images {
                    let label = std::path::Path::new(&path)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.push(&label, "", Action::Choose(path));
                    self.items.last_mut().unwrap().0.image = pictures::image(p);
                }
            }
        }
    }
    fn worker(
        &self,
        job: impl FnOnce() -> Result<Loaded, String> + Send + 'static,
    ) -> Task<Message> {
        let n = self.generation;
        Task::perform(
            async move {
                tokio::task::spawn_blocking(job)
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |r| Message::Deck(Event::Loaded(n, r)),
        )
    }
    fn close(&mut self) {
        self.generation += 1;
        self.levels = [None; 3];
        self.view.clear();
        self.items.clear();
        self.apps.clear();
        self.icons.clear();
        self.detail.clear();
        self.filter.clear();
        self.preview = Default::default();
    }
}

impl Panel {
    pub fn deck_event(&mut self, event: Event) -> Task<Message> {
        let o = &self.config.impulse;
        let d = &mut self.deck;
        match event {
            Event::Close => d.close(),
            Event::Ocr(n, result) => {
                if d.generation == n {
                    d.view = "translate".into();
                    d.title = "Screen selection".into();
                    d.columns = 2;
                    match result {
                        Ok(text) => {
                            d.detail = text.clone();
                            d.push("Copy", "", Action::Copy(text.clone()));
                            if o.enabled("sidebar.translator.enable") {
                                d.push("Translate", "Google Translate", Action::Translate(text));
                            }
                        }
                        Err(e) => d.detail = e,
                    }
                }
            }
            Event::Track(s) => d.media = s,
            Event::Stats(s) => d.resources = s,
            Event::Weather(s) => d.weather = s,
            Event::Icons(n, icons) => {
                if n == d.generation {
                    d.icons
                        .extend(icons.into_iter().map(|(i, p)| (i, pictures::image(p))));
                    for (tile, action) in &mut d.items {
                        if let Action::App(i) = action
                            && let Some(icon) = d.icons.get(i)
                        {
                            tile.image = icon.clone();
                        }
                    }
                }
            }
            Event::Loaded(n, r) => {
                if n == d.generation {
                    d.answer(r, o);
                    if d.view == "start" {
                        let names: Vec<_> = d
                            .items
                            .iter()
                            .filter_map(|(_, a)| match a {
                                Action::App(i) => Some((*i, d.apps[*i].icon.clone()?)),
                                _ => None,
                            })
                            .collect();
                        let stream = koon_core::stream::channel(2, async move |mut output| {
                            use futures::SinkExt;
                            for batch in names.chunks(16) {
                                let batch = batch.to_vec();
                                let icons = tokio::task::spawn_blocking(move || {
                                    batch
                                        .into_iter()
                                        .filter_map(|(i, name)| {
                                            Some((i, pictures::icon(&name, 64)?))
                                        })
                                        .collect::<Vec<_>>()
                                })
                                .await
                                .unwrap_or_default();
                                if output.send(icons).await.is_err() {
                                    break;
                                }
                            }
                        });
                        return Task::run(stream, move |batch| {
                            Message::Deck(Event::Icons(n, batch))
                        });
                    }
                }
            }
            Event::Filter(text) => {
                d.filter = text;
                if d.view == "start" {
                    d.apps(o);
                }
            }
            Event::Pick(i) => {
                if let Some((_, a)) = d.items.get(i) {
                    return Task::done(Message::Deck(Event::Action(a.clone())));
                }
            }
            Event::Submit(s) => {
                if s.trim().is_empty() {
                    return Task::none();
                }
                if d.view == "start" {
                    return Task::done(Message::Deck(Event::Pick(0)));
                }
                let o = o.clone();
                let view = d.view.clone();
                d.generation += 1;
                d.detail = "…".into();
                return d.worker(move || match view.as_str() {
                    "assistant" => services::ask(&o, &s).map(Loaded::Answer),
                    "translate" => services::translate(&o, &s).map(Loaded::Answer),
                    "todo" => services::todos(Some((&s, 0)))
                        .map(Loaded::Todos)
                        .map_err(|e| e.to_string()),
                    _ => Err("Unavailable".into()),
                });
            }
            Event::Levels(n, levels) => {
                if n == d.generation {
                    d.levels = levels;
                }
            }
            Event::Level(i, value) => {
                if i < 3 && d.levels[i].is_some() {
                    d.levels[i] = Some(value);
                    return Task::perform(
                        async move {
                            match i {
                                0 => audio::set_volume(value).await,
                                1 => audio::set_input_volume(value).await,
                                _ => return koon_core::brightness::set(value).await,
                            }
                            Ok(())
                        },
                        Message::Done,
                    );
                }
            }
            Event::Elapsed(id) => {
                if d.timer_id == id {
                    d.timer = None;
                    let msg = if d.focus_timer {
                        d.cycles += 1;
                        if d.cycles
                            >= o.number("time.pomodoro.cyclesBeforeLongBreak").max(1.) as u32
                        {
                            d.cycles = 0;
                            "Time for a long break"
                        } else {
                            "Time for a short break"
                        }
                    } else {
                        "Break complete"
                    };
                    return Task::batch([
                        services_sound(o, "sounds.pomodoro", "complete"),
                        Task::perform(
                            async move { notify_center::alert("clock", "Pomodoro", msg).await },
                            |_| Message::Finished,
                        ),
                    ]);
                }
            }
            Event::Action(action) => match action {
                Action::ScreenText | Action::PickColor => {
                    let color = matches!(action, Action::PickColor);
                    d.close();
                    let n = d.generation;
                    return Task::perform(
                        async move {
                            tokio::time::sleep(Duration::from_millis(160)).await;
                            services::screen_text(color).await
                        },
                        move |r| Message::Deck(Event::Ocr(n, r)),
                    );
                }
                Action::Translate(s) => return self.deck_event(Event::Submit(s)),
                Action::Toggle(key) => {
                    d.close();
                    let opts = o.clone();
                    return Task::perform(
                        async move { services::toggle(&key, opts).await },
                        Message::Done,
                    );
                }
                Action::View(name) => return self.deck_event(Event::Open(name)),
                Action::Run(cmd) => {
                    d.close();
                    return Task::perform(
                        async move { launch::spawn_shell(&cmd, None).map_err(|e| e.to_string()) },
                        Message::Done,
                    );
                }
                Action::App(i) => {
                    if let Some(app) = d.apps.get(i).cloned() {
                        let terminal = self.config.terminal.clone();
                        d.close();
                        return Task::perform(
                            async move {
                                launch::launch_entry(&app, &terminal).map_err(|e| e.to_string())
                            },
                            Message::Done,
                        );
                    }
                }
                Action::Workspace(id) => {
                    d.close();
                    return Task::done(Message::WorkspaceActivate(id));
                }
                Action::Window(id) => {
                    if let Some(c) = &d.control {
                        c.activate(id);
                    }
                    d.close();
                }
                Action::Power(a) => {
                    d.items.clear();
                    d.push(a.label(), "Confirm", Action::Confirm(a));
                    d.view_link("Cancel", "session");
                }
                Action::Confirm(a) => {
                    d.close();
                    return Task::done(Message::Session(a));
                }
                Action::Choose(path) => {
                    return self.deck_event(Event::Action(Action::Run(format!(
                        "koon-wall --set {}",
                        launch::shell_quote(&path)
                    ))));
                }
                Action::Copy(s) => {
                    d.close();
                    return Task::perform(
                        async move { launch::copy_to_clipboard(&s).map_err(|e| e.to_string()) },
                        Message::Done,
                    );
                }
                Action::Delete(i) => {
                    return d.worker(move || {
                        services::todos(Some(("", i)))
                            .map(Loaded::Todos)
                            .map_err(|e| e.to_string())
                    });
                }
                Action::Key(s) => {
                    return Task::perform(
                        async move {
                            let mut cmd = tokio::process::Command::new("wtype");
                            if matches!(s.as_str(), "Return" | "BackSpace" | "space") {
                                cmd.arg("-k");
                            }
                            if cmd
                                .arg(s)
                                .status()
                                .await
                                .map_err(|e| e.to_string())?
                                .success()
                            {
                                Ok(())
                            } else {
                                Err("Virtual keyboard unavailable".into())
                            }
                        },
                        Message::Done,
                    );
                }
                Action::Switch => {
                    let family = if o.waffle() { "ii" } else { "waffle" };
                    d.close();
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                Options::save("panelFamily", family.into())
                            })
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?;
                            koon_core::dbus::shell::emit_reload().await
                        },
                        Message::Done,
                    );
                }
                Action::Timer(seconds) => {
                    d.focus_timer = seconds == o.number("time.pomodoro.focus") as u64;
                    d.timer_id += 1;
                    let id = d.timer_id;
                    if seconds == 0 {
                        d.timer = None;
                        return Task::none();
                    }
                    let delay = Duration::from_secs(seconds);
                    d.timer = Some(Instant::now() + delay);
                    return Task::perform(
                        async move { tokio::time::sleep(delay).await },
                        move |_| Message::Deck(Event::Elapsed(id)),
                    );
                }
                Action::None => {}
            },
            Event::Open(view) => {
                let toggle = view == d.view;
                d.close();
                if toggle {
                    return Task::none();
                }
                match view.as_str() {
                    "launcher" => return Task::done(Message::OpenLauncher),
                    "quick-settings" => return Task::done(Message::ToggleQuickSettings),
                    "notifications" => return Task::done(Message::Bell),
                    "wallpaper-selector" if o.enabled("wallpaperSelector.useSystemFileDialog") => {
                        return Task::done(Message::Launch("koon-wall"));
                    }
                    "overview" if !o.enabled("overview.enable") => {
                        return Task::done(Message::OpenLauncher);
                    }
                    _ => (),
                }
                if !VIEWS.contains(&view.as_str()) {
                    return Task::none();
                }
                d.view = view.clone();
                d.columns = 2;
                d.title = view.replace('-', " ");
                if let Some(s) = d.title.get_mut(0..1) {
                    s.make_ascii_uppercase();
                }
                match view.as_str() {
                    "overview" => {
                        d.title = if o.waffle() { "Task view" } else { "Overview" }.into();
                        d.columns = o.number("overview.columns").clamp(1., 10.) as i32;
                        let rows = o.number("overview.rows").clamp(1., 10.) as usize;
                        let cols = d.columns as usize;
                        for pos in 0..cols * rows {
                            let x = if o.enabled("overview.orderRightLeft") {
                                cols - 1 - pos % cols
                            } else {
                                pos % cols
                            };
                            let y = if o.enabled("overview.orderBottomUp") {
                                rows - 1 - pos / cols
                            } else {
                                pos / cols
                            };
                            if let Some(ws) = self.workspaces.get(y * cols + x) {
                                d.push(&ws.name, "Workspace", Action::Workspace(ws.id));
                                d.items.last_mut().unwrap().0.active = ws.active;
                            }
                        }
                        for w in self.windows.iter() {
                            d.push(&w.title, &w.app_id, Action::Window(w.id));
                        }
                        d.view_link("Applications", "launcher");
                    }
                    "sidebar-left" => {
                        d.title = "Assistant".into();
                        d.view_link("AI chat", "assistant");
                        d.view_link("Translate", "translate");
                        d.view_link("Shortcuts", "cheatsheet");
                        d.view_link("Screen tools", "tools");
                        d.command("Clipboard", "koon-clip --toggle");
                        d.view_link("Wallpaper", "wallpaper-selector");
                    }
                    "action-center" | "sidebar-right" => {
                        d.title = if o.waffle() { "Action center" } else { "Today" }.into();
                        d.detail = format!("{}\n{}", self.now.format("%A, %d %B"), d.weather);
                        if !o.waffle()
                            && o.text("sidebar.quickToggles.style") == "android"
                            && o.changed("sidebar.quickToggles.android.columns")
                        {
                            d.columns = (o.number("sidebar.quickToggles.android.columns") as i32)
                                .clamp(1, 5);
                        }
                        let toggles = if o.waffle() {
                            o.strings("waffles.actionCenter.toggles")
                                .collect::<Vec<_>>()
                        } else {
                            o.value("sidebar.quickToggles.android.toggles")
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|v| v["type"].as_str())
                                .collect()
                        };
                        for key in toggles {
                            let label = match key {
                                "audio" => "Mute audio",
                                "mic" => "Mute mic",
                                "network" => "Wi-Fi",
                                "bluetooth" => "Bluetooth",
                                "powerProfile" => "Power profile",
                                "darkMode" => "Dark mode",
                                "notifications" => "Do not disturb",
                                "nightLight" => "Night light",
                                "gameMode" => "Game mode",
                                "colorPicker" => {
                                    d.push("Pick colour", "Centre of selection", Action::PickColor);
                                    continue;
                                }
                                "screenSnip" => {
                                    d.command("Screen snip", "koon-capture --region");
                                    continue;
                                }
                                "onScreenKeyboard" => {
                                    d.view_link("Keyboard", "osk");
                                    continue;
                                }
                                "koonDsp" => {
                                    d.command("Kōon DSP", "koondsp");
                                    continue;
                                }
                                _ => continue,
                            };
                            d.push(label, "", Action::Toggle(key.into()));
                        }
                        d.view_link("Quick Settings", "quick-settings");
                        d.view_link("Notifications", "notifications");
                        d.view_link("Calendar", "calendar");
                        d.view_link("To-do", "todo");
                        d.view_link("Pomodoro", "pomodoro");
                        d.view_link("Now playing", "media");
                        d.view_link("Keyboard", "osk");
                        d.view_link("Tools", "tools");
                        d.command("Settings", "koon-settings");
                        d.view_link("Power", "session");
                        d.push(
                            "Panel family",
                            if o.waffle() {
                                "Waffle"
                            } else {
                                "Illogical Impulse"
                            },
                            Action::Switch,
                        );
                        d.command("Audio mixer", o.text("apps.volumeMixer"));
                        d.command("Wi-Fi settings", o.text("apps.network"));
                        d.command("Ethernet settings", o.text("apps.networkEthernet"));
                        d.command("Bluetooth settings", o.text("apps.bluetooth"));
                    }
                    "tools" => {
                        d.push("Read screen text", "English · Türkçe", Action::ScreenText);
                        d.command("Save replay", "koon-capture --save-replay");
                        d.command("Screen snip", "koon-capture --region");
                        d.command("Capture", "koon-capture");
                        d.view_link("Crosshair", "crosshair");
                        d.view_link("Floating image", "image");
                        d.view_link("Translate text", "translate");
                        d.view_link("Wallpaper", "wallpaper-selector");
                        d.command("Kōon DSP", "koondsp");
                        d.command("Performance", "koon-perf");
                        d.push("Pick colour", "Centre of selection", Action::PickColor);
                        d.command("Task manager", o.text("apps.taskManager"));
                        d.command("User settings", o.text("apps.manageUser"));
                        d.command("Change password", o.text("apps.changePassword"));
                        d.command("Updates", "koon-hub");
                        d.command("Night light", "koon-settings --page display");
                    }
                    "media" => {
                        d.columns = 3;
                        for (label, cmd) in [
                            ("Previous", "previous"),
                            ("Play / pause", "play-pause"),
                            ("Next", "next"),
                        ] {
                            d.command(label, &format!("playerctl {cmd}"));
                        }
                    }
                    "session" => {
                        for a in SessionAction::ALL {
                            d.push(a.label(), "", Action::Power(a));
                        }
                    }
                    "calendar" => {
                        d.columns = 7;
                        let locale = koon_core::locale::parse_locale(
                            &o.text("calendar.locale").replace('-', "_"),
                        )
                        .unwrap_or(self.locale);
                        let count =
                            if o.waffle() && o.enabled("waffles.calendar.force2CharDayOfWeek") {
                                2
                            } else {
                                usize::MAX
                            };
                        d.title = self.now.format_localized("%B %Y", locale).to_string();
                        let first = self.now.date_naive().with_day(1).unwrap();
                        for n in 0..7 {
                            d.push(
                                &(first
                                    - chrono::Duration::days(
                                        first.weekday().num_days_from_monday().into(),
                                    )
                                    + chrono::Duration::days(n))
                                .format_localized("%a", locale)
                                .to_string()
                                .chars()
                                .take(count)
                                .collect::<String>(),
                                "",
                                Action::None,
                            );
                        }
                        for _ in 0..first.weekday().num_days_from_monday() {
                            d.push("", "", Action::None);
                        }
                        for day in 1..=31 {
                            if first.with_day(day).is_some() {
                                d.push(&day.to_string(), "", Action::None);
                                d.items.last_mut().unwrap().0.active = day == self.now.day();
                            }
                        }
                    }
                    "pomodoro" => {
                        for (label, key) in [
                            ("Focus", "focus"),
                            ("Short break", "breakTime"),
                            ("Long break", "longBreak"),
                        ] {
                            let seconds =
                                o.number(&format!("time.pomodoro.{key}")).clamp(1., 86400.) as u64;
                            d.push(
                                label,
                                &format!("{} min", seconds / 60),
                                Action::Timer(seconds),
                            );
                        }
                        d.push("Stop", "", Action::Timer(0));
                    }
                    "osk" => {
                        d.title = "Keyboard".into();
                        d.columns = 10;
                        let keys = if o.text("osk.layout").starts_with("azerty") {
                            "azertyuiopqsdfghjklmwxcvbn"
                        } else {
                            "qwertyuiopasdfghjklzxcvbnm"
                        };
                        for c in "1234567890".chars().chain(keys.chars()) {
                            d.push(&c.to_string(), "", Action::Key(c.to_string()));
                        }
                        for (label, key) in [
                            (".", "."),
                            ("Space", "space"),
                            ("⌫", "BackSpace"),
                            ("↵", "Return"),
                        ] {
                            d.push(label, "", Action::Key(key.into()));
                        }
                    }
                    "start" | "todo" | "wallpaper-selector" | "cheatsheet" | "image" => {
                        if view == "start" {
                            d.columns = 4;
                        }
                        if view == "todo" {
                            d.columns = 1;
                        }
                        d.detail = "…".into();
                        let o = o.clone();
                        return d.worker(move || load(&view, &o));
                    }
                    "assistant" => d.detail = "A message is sent only when you press Enter.".into(),
                    "translate" => d.detail = "Enter sends the text to Google Translate.".into(),
                    _ => (),
                }
                if matches!(view.as_str(), "sidebar-right" | "action-center")
                    && o.enabled("sidebar.quickSliders.enable")
                {
                    let n = d.generation;
                    let (v, m, b) = (
                        o.enabled("sidebar.quickSliders.showVolume"),
                        o.enabled("sidebar.quickSliders.showMic"),
                        o.enabled("sidebar.quickSliders.showBrightness"),
                    );
                    let read = Task::perform(
                        async move {
                            let (volume, mic, screen) = tokio::join!(
                                audio::get(),
                                audio::get_input(),
                                koon_core::brightness::get()
                            );
                            [
                                volume.filter(|_| v).map(|v| v.percent),
                                mic.filter(|_| m).map(|v| v.percent),
                                screen.filter(|_| b),
                            ]
                        },
                        move |values| Message::Deck(Event::Levels(n, values)),
                    );
                    return Task::batch([self.close_popovers(), read]);
                }
                return self.close_popovers();
            }
        }
        Task::none()
    }
    pub fn sync_deck(&self, ui: &DeckWindow) {
        let d = &self.deck;
        let opts = &self.config.impulse;
        let view = d.view.as_str();
        apply_look(ui, &self.look);
        ui.set_title_text(d.title.as_str().into());
        let detail = match view {
            "media" => d.media.clone(),
            "pomodoro" => d
                .timer
                .map(|end| {
                    format!(
                        "{} min",
                        end.saturating_duration_since(Instant::now())
                            .as_secs()
                            .div_ceil(60)
                    )
                })
                .unwrap_or_default(),
            _ => d.detail.clone(),
        };
        ui.set_detail(detail.into());
        ui.set_keyboard(view == "osk");
        ui.set_calendar(view == "calendar");
        ui.set_overview(view == "overview");
        ui.set_crosshair(view == "crosshair");
        ui.set_preview(d.preview.clone());
        ui.set_image_scale(opts.number("overlay.floatingImage.scale").clamp(0.05, 1.) as f32);
        ui.set_overlay_alpha(opts.number("overlay.clickthroughOpacity").clamp(0.05, 1.) as f32);
        ui.set_zoom(opts.enabled("overlay.openingZoomAnimation"));
        ui.set_overview_scale(opts.number("overview.scale").clamp(0.08, 0.5) as f32);
        ui.set_key_size(if view == "cheatsheet" {
            opts.number("cheatsheet.fontSize.key").clamp(8., 26.) as f32
        } else {
            0.
        });
        ui.set_comment_size(if view == "cheatsheet" {
            opts.number("cheatsheet.fontSize.comment").clamp(8., 22.) as f32
        } else {
            0.
        });
        ui.set_title_family(opts.text("appearance.fonts.title").into());
        ui.set_waffle(opts.waffle());
        ui.set_bottom(if opts.waffle() {
            opts.enabled("waffles.bar.bottom")
        } else {
            opts.enabled("bar.bottom")
        });
        ui.set_left(matches!(view, "sidebar-left" | "assistant" | "translate"));
        ui.set_wide(matches!(
            view,
            "osk" | "cheatsheet" | "overview" | "start" | "wallpaper-selector"
        ));
        ui.set_centered(matches!(view, "session" | "media"));
        ui.set_editable(matches!(view, "start" | "todo" | "assistant" | "translate"));
        ui.set_hint(
            match view {
                "start" => "Find an app",
                "todo" => "Add a task",
                "assistant" => "Ask…",
                _ => "Translate…",
            }
            .into(),
        );
        ui.set_dim(opts.enabled("overlay.darkenScreen"));
        ui.set_levels(refreshed(
            ui.get_levels(),
            d.levels.map(|v| v.map_or(-1, i32::from)).to_vec(),
        ));
        ui.set_columns(d.columns.max(1));
        ui.set_tiles(refreshed(
            ui.get_tiles(),
            d.items.iter().map(|(t, _)| t.clone()).collect(),
        ));
    }

    pub fn sync_desktop(&self, ui: &DesktopWindow) {
        apply_look(ui, &self.look);
        let o = &self.config.impulse;
        let fullscreen = self.windows.iter().any(|w| w.activated && w.fullscreen)
            && o.enabled("background.hideWhenFullscreen");
        let clock = |key: &str| o.enabled(&format!("background.widgets.clock.{key}"));
        let number = |key: &str| o.number(&format!("background.widgets.clock.{key}")) as f32;
        let cookie = !o.waffle() && o.text("background.widgets.clock.style") == "cookie";
        ui.set_cookie(cookie);
        ui.set_ticks(clock("cookie.timeIndicators"));
        ui.set_marks(clock("cookie.hourMarks"));
        ui.set_dial(
            o.text("background.widgets.clock.cookie.dialNumberStyle")
                .into(),
        );
        ui.set_fill(o.text("background.widgets.clock.cookie.hourHandStyle") == "fill");
        ui.set_minute_style(
            o.text("background.widgets.clock.cookie.minuteHandStyle")
                .into(),
        );
        ui.set_second_style(
            o.text("background.widgets.clock.cookie.secondHandStyle")
                .into(),
        );
        ui.set_second(self.now.second() as f32);
        ui.set_bubble(o.text("background.widgets.clock.cookie.dateStyle") == "bubble");
        ui.set_rotate(clock("cookie.constantlyRotate") && !self.look.calm);
        ui.set_vertical(clock("digital.vertical"));
        ui.set_roundness(number("digital.font.roundness").clamp(0., 100.));
        ui.set_stretch(number("digital.font.width").clamp(50., 150.) / 100.);
        ui.set_adaptive(clock("digital.adaptiveAlignment"));
        ui.set_sides(number("cookie.sides").clamp(4., 36.) as i32);
        ui.set_clock_visible(!fullscreen && clock("enable") && !clock("showOnlyWhenLocked"));
        ui.set_date_visible(if cookie {
            clock("cookie.dateInClock")
        } else {
            clock("digital.showDate")
        });
        ui.set_clock_size(number("digital.font.size").clamp(18., 220.));
        ui.set_family(
            o.text("background.widgets.clock.digital.font.family")
                .into(),
        );
        ui.set_weight(number("digital.font.weight") as i32);
        ui.set_hour((self.now.hour() % 12) as f32 + self.now.minute() as f32 / 60.);
        ui.set_minute(self.now.minute() as f32);
        ui.set_clock_x(number("x"));
        ui.set_clock_y(number("y"));
        let shift = if o.enabled("background.parallax.enableWorkspace") {
            self.workspace as f32 * 12. * o.number("background.parallax.widgetsFactor") as f32
        } else {
            0.
        };
        let side = if !self.deck.view.is_empty() && o.enabled("background.parallax.enableSidebar") {
            24.
        } else {
            0.
        };
        let vertical = o.enabled("background.parallax.vertical")
            || (o.enabled("background.parallax.autoVertical")
                && ui.window().size().height > ui.window().size().width);
        ui.set_offset_x(if vertical { side } else { shift + side });
        ui.set_offset_y(if vertical { shift } else { 0. });
        let time = self.now.format(&self.config.panel.clock_format).to_string();
        ui.set_time(
            if clock("digital.vertical") {
                time.replacen(':', "\n", 1)
            } else {
                time
            }
            .into(),
        );
        ui.set_date(
            self.now
                .format_localized(&self.config.panel.date_format, self.locale)
                .to_string()
                .into(),
        );
        ui.set_quote(if clock("quote.enable") {
            o.text("background.widgets.clock.quote.text").into()
        } else {
            Default::default()
        });
        ui.set_weather_x(o.number("background.widgets.weather.x") as f32);
        ui.set_weather_y(o.number("background.widgets.weather.y") as f32);
        ui.set_weather(
            if !fullscreen && o.enabled("background.widgets.weather.enable") {
                self.deck.weather.as_str().into()
            } else {
                Default::default()
            },
        );
    }
}
