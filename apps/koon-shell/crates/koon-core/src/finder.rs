//! What the search finds, for the overview and for the start menu: programs,
//! what the shell can do, sums, commands, the web, the clipboard and emoji.
//!
//! The first character can say what is meant (`search.prefix.*`): `>` a
//! program, `/` an action, `;` the clipboard, `:` an emoji, `=` a sum, `$` a
//! command, `?` the web. Without one, programs come first and the rest follows.
//!
//! [`Library::find`] only looks; [`Library::perform`] does what was chosen.

use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use crate::clips::{Clip, Content};
use crate::config::Config;
use crate::dbus::session::{self, SessionAction};
use crate::desktop::{self, DesktopEntry};
use crate::history::{self, History};
use crate::icons::symbolic;
use crate::impulse::Options;
use crate::locale::text;
use crate::services::{self, encode};
use crate::virtual_keys::{VirtualKeys, modifier};
use crate::{calc, clips, ipc, launch};

/// More results than these are never looked through.
const MOST: usize = 60;

/// What a result is. Also the order of the headings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    App,
    Action,
    Clip,
    Emoji,
    Sum,
    Command,
    Web,
}

impl Topic {
    pub const ALL: [Topic; 7] = [
        Topic::App,
        Topic::Action,
        Topic::Clip,
        Topic::Emoji,
        Topic::Sum,
        Topic::Command,
        Topic::Web,
    ];

    /// The option with its prefix.
    pub fn option(self) -> &'static str {
        match self {
            Topic::App => "search.prefix.app",
            Topic::Action => "search.prefix.action",
            Topic::Clip => "search.prefix.clipboard",
            Topic::Emoji => "search.prefix.emojis",
            Topic::Sum => "search.prefix.math",
            Topic::Command => "search.prefix.shellCommand",
            Topic::Web => "search.prefix.webSearch",
        }
    }

    /// One of them.
    pub fn name(self) -> &'static str {
        match self {
            Topic::App => text("App", "Uygulama"),
            Topic::Action => text("Action", "Eylem"),
            Topic::Clip => text("Clipboard", "Pano"),
            Topic::Emoji => "Emoji",
            Topic::Sum => text("Math result", "Hesap sonucu"),
            Topic::Command => text("Command", "Komut"),
            Topic::Web => text("Web search", "Web araması"),
        }
    }

    /// All of them.
    pub fn plural(self) -> &'static str {
        match self {
            Topic::App => text("Apps", "Uygulamalar"),
            Topic::Action => text("Actions", "Eylemler"),
            Topic::Clip => text("Clipboard", "Pano"),
            Topic::Emoji => text("Emojis", "Emojiler"),
            Topic::Sum => text("Math", "Hesap"),
            Topic::Command => text("Commands", "Komutlar"),
            Topic::Web => "Web",
        }
    }
}

/// The picture of a result.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// The name of an icon of the theme, or the path of a file.
    Icon(String),
    Glyph(&'static [u8]),
    /// An emoji.
    Text(String),
    /// A picture that was copied.
    Picture(PathBuf),
}

/// What the shell does itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// With what follows it: a colour, or nothing for that of the wallpaper.
    Accent,
    Dark,
    Light,
    RandomWallpaper,
    WebWallpaper,
    Wallpaper,
    Todo,
    /// The last n of the clipboard, `4i` for pictures.
    Paste,
    WipeClipboard,
    Session(SessionAction),
}

/// What happens when a result is chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum Deed {
    /// By its desktop file ID.
    Open(String),
    /// One of the other things that an app can do.
    OpenWith(String, usize),
    Copy(String),
    Clip(Clip),
    ForgetClip(u64),
    Run {
        command: String,
        terminal: bool,
    },
    Web(String),
    Order(Order, String),
    Script(PathBuf, String),
}

/// Something else to do with a result.
#[derive(Debug, Clone, PartialEq)]
pub struct More {
    pub name: String,
    pub mark: Mark,
    pub deed: Deed,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub kind: Topic,
    pub name: String,
    /// More about it, or nothing.
    pub about: String,
    /// What Enter does, in one word.
    pub verb: &'static str,
    pub mark: Mark,
    pub deed: Deed,
    pub more: Vec<More>,
}

impl Hit {
    /// What it has over a word of its own kind: `#12` for one of the clipboard.
    pub fn kind_name(&self) -> String {
        match &self.deed {
            Deed::Clip(clip) => format!("#{}", clip.id),
            _ => self.kind.name().to_owned(),
        }
    }
}

const ORDERS: [(&str, Order); 9] = [
    ("accentcolor", Order::Accent),
    ("dark", Order::Dark),
    ("konachanwallpaper", Order::WebWallpaper),
    ("light", Order::Light),
    ("randomwallpaper", Order::RandomWallpaper),
    ("superpaste", Order::Paste),
    ("todo", Order::Todo),
    ("wallpaper", Order::Wallpaper),
    ("wipeclipboard", Order::WipeClipboard),
];

/// With the words that find them, in both languages.
const SESSION: [(SessionAction, &str); 6] = [
    (SessionAction::Lock, "lock screen kilitle ekranı kilit"),
    (
        SessionAction::Logout,
        "log out logout sign out exit session oturumu kapat çıkış",
    ),
    (SessionAction::Suspend, "suspend sleep uyut uyku askıya al"),
    (SessionAction::Hibernate, "hibernate hazırda beklet"),
    (SessionAction::Reboot, "restart reboot yeniden başlat"),
    (
        SessionAction::PowerOff,
        "shut down shutdown power off poweroff bilgisayarı kapat",
    ),
];

struct Emoji {
    picture: &'static str,
    /// English and Turkish.
    names: [&'static str; 2],
    words: [&'static str; 2],
}

static EMOJI: LazyLock<Vec<Emoji>> = LazyLock::new(|| {
    let lines = include_str!("emoji.txt").lines();
    let lines = lines.filter(|line| !line.starts_with("# "));
    let emoji = lines.filter_map(|line| {
        let mut parts = line.split('\t');
        let mut next = || parts.next();
        let (picture, en, words_en, tr, words_tr) = (next()?, next()?, next()?, next()?, next()?);
        Some(Emoji {
            picture,
            names: [en, tr],
            words: [words_en, words_tr],
        })
    });
    emoji.collect()
});

/// Programs of the user's own in `~/.config/koon/actions`, by their name
/// without an extension.
pub fn scripts() -> Vec<(String, PathBuf)> {
    use std::os::unix::fs::PermissionsExt;
    let folder = crate::config::config_home().join("koon/actions");
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let scripts = files.filter_map(|file| {
        let path = file.path();
        let about = path.metadata().ok()?;
        let runs = about.is_file() && about.permissions().mode() & 0o111 != 0;
        let name = path.file_stem()?.to_str()?.to_owned();
        runs.then_some((name, path))
    });
    let mut scripts: Vec<_> = scripts.collect();
    scripts.sort();
    scripts
}

/// What is looked through.
#[derive(Debug, Clone, Default)]
pub struct Library {
    pub apps: Vec<DesktopEntry>,
    /// [`desktop::apps_stamp`] of these.
    pub stamp: u64,
    pub history: History,
    pub scripts: Vec<(String, PathBuf)>,
    pub clips: Vec<Clip>,
    /// The name of the network, for `workSafety.enable.clipboard`.
    pub network: String,
}

/// What of a query is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Query<'a> {
    /// What its prefix says.
    pub kind: Option<Topic>,
    pub words: &'a str,
}

impl<'a> Query<'a> {
    pub fn of(o: &Options, text: &'a str) -> Self {
        let typed = text.trim_start();
        // A longer prefix can begin with a shorter one.
        let mut kinds = Topic::ALL.map(|kind| (kind, o.text(kind.option())));
        kinds.sort_by_key(|(_, prefix)| Reverse(prefix.len()));
        for (kind, prefix) in kinds {
            if !prefix.is_empty()
                && let Some(words) = typed.strip_prefix(prefix)
            {
                return Self {
                    kind: Some(kind),
                    words: words.trim_start(),
                };
            }
        }
        Self {
            kind: None,
            words: typed,
        }
    }
}

/// What has changed since the last time, from [`look_around`].
#[derive(Debug, Clone)]
pub struct Found {
    /// Only if they are not the same any more.
    pub apps: Option<(u64, Vec<DesktopEntry>)>,
    scripts: Vec<(String, PathBuf)>,
    clips: Vec<Clip>,
    network: String,
}

/// Reads again what a search looks through. `stamp` is that of the programs
/// that are known.
pub async fn look_around(stamp: u64, o: Options) -> Found {
    let network = async {
        if !o.enabled("workSafety.enable.clipboard") {
            return String::new();
        }
        crate::dbus::network::status().await.label()
    };
    let files = tokio::task::spawn_blocking(move || {
        let now = desktop::apps_stamp();
        let apps = (now != stamp).then(|| (now, desktop::load_all()));
        (apps, scripts(), clips::load())
    });
    let (network, files) = futures::join!(network, files);
    let (apps, scripts, clips) = files.unwrap_or_default();
    Found {
        apps,
        scripts,
        clips,
        network,
    }
}

impl Library {
    pub fn load() -> Self {
        Self {
            stamp: desktop::apps_stamp(),
            apps: desktop::load_all(),
            history: History::load(),
            ..Self::default()
        }
    }

    /// Whether the programs are others now.
    pub fn take(&mut self, found: Found) -> bool {
        self.scripts = found.scripts;
        self.clips = found.clips;
        self.network = found.network;
        let Some((stamp, apps)) = found.apps else {
            return false;
        };
        (self.stamp, self.apps) = (stamp, apps);
        true
    }

    /// All programs, those used most first.
    pub fn browse(&self) -> Vec<&DesktopEntry> {
        let now = history::now_secs();
        let often = |i: usize| self.history.score(&self.apps[i].id, now);
        let found = desktop::search_ranked(&self.apps, "", often);
        found.into_iter().map(|i| &self.apps[i]).collect()
    }

    pub fn is_used(&self, app: &DesktopEntry) -> bool {
        self.history.score(&app.id, history::now_secs()) > 0.
    }

    /// Does what was chosen. A program counts as used from now on: save
    /// [`Self::history`] then.
    pub fn perform(
        &mut self,
        deed: &Deed,
        config: &Config,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static + use<> {
        // Detached, so these do not wait.
        let started = match deed {
            Deed::Open(id) | Deed::OpenWith(id, _) => {
                let app = self.app(id).cloned();
                self.history.record(id, history::now_secs());
                let action = match deed {
                    Deed::OpenWith(_, i) => Some(*i),
                    _ => None,
                };
                app.ok_or_else(|| format!("{id} is not there any more"))
                    .and_then(|mut app| {
                        if let Some(action) = action.and_then(|i| app.actions.get(i)) {
                            app.exec = action.exec.clone();
                        }
                        launch::launch_entry(&app, config.impulse.terminal())
                            .map_err(|e| e.to_string())
                    })
            }
            Deed::Copy(text) => launch::copy_to_clipboard(text).map_err(|e| e.to_string()),
            Deed::Clip(clip) => clip.copy().map_err(|e| e.to_string()),
            Deed::Run { command, terminal } => {
                launch::run_command(command, *terminal, config.impulse.terminal())
                    .map_err(|e| e.to_string())
            }
            Deed::Web(url) => {
                let open = format!("xdg-open {}", launch::shell_quote(url));
                launch::spawn_shell(&open, None).map_err(|e| e.to_string())
            }
            Deed::Script(path, argument) => {
                let mut command = launch::shell_quote(&path.to_string_lossy());
                if !argument.is_empty() {
                    command = format!("{command} {}", launch::shell_quote(argument));
                }
                launch::spawn_shell(&command, None).map_err(|e| e.to_string())
            }
            Deed::ForgetClip(id) => {
                self.clips.retain(|clip| clip.id != *id);
                Ok(())
            }
            Deed::Order(..) => Ok(()),
        };
        let deed = deed.clone();
        let lock = config.lock_command.clone();
        let clips = match &deed {
            Deed::Order(Order::Paste, which) => last_clips(&self.clips, which),
            _ => Vec::new(),
        };
        async move {
            started?;
            match deed {
                Deed::ForgetClip(id) => blocking(move || clips::forget(id)).await,
                Deed::Order(Order::Paste, _) => paste(clips).await,
                Deed::Order(order, what) => follow(order, what, &lock).await,
                _ => Ok(()),
            }
        }
    }

    pub fn app(&self, id: &str) -> Option<&DesktopEntry> {
        self.apps.iter().find(|app| app.id == id)
    }

    /// By the name of its file, with `.desktop` or without.
    pub fn pinned(&self, name: &str) -> Option<&DesktopEntry> {
        self.apps
            .iter()
            .find(|app| app.stem() == name || app.id == name)
    }

    /// The results, the best ones first. `rest` is what comes after the
    /// programs, which can wait for the next key.
    pub fn find(&self, o: &Options, text: &str, rest: bool) -> Vec<Hit> {
        let query = Query::of(o, text);
        let words = query.words.trim_end();
        if query.kind.is_none() && words.is_empty() {
            return Vec::new();
        }
        let sloppy = o.enabled("search.sloppy");
        let mut hits = match query.kind {
            Some(Topic::Clip) => return self.clipboard(o, words),
            Some(Topic::Emoji) => return emoji(words, sloppy),
            Some(Topic::App) => return self.programs(words, sloppy),
            Some(Topic::Action) => return self.actions(o, query.words, true),
            Some(Topic::Sum) => sum(words).into_iter().collect(),
            Some(Topic::Command) => commands(words),
            Some(Topic::Web) => web(o, words).into_iter().collect::<Vec<_>>(),
            None => Vec::new(),
        };
        if words.is_empty() {
            return hits;
        }
        // A number is more likely a sum than a program.
        let number = words.starts_with(|c: char| c.is_ascii_digit());
        if query.kind.is_none() && number {
            hits.extend(sum(words));
        }
        if query.kind.is_some() {
            return hits;
        }
        hits.extend(self.programs(words, sloppy));
        if !rest {
            return hits;
        }
        hits.extend(self.actions(o, words, false));
        if o.enabled("search.prefix.showDefaultActionsWithoutPrefix") {
            if !number && calc::looks_like_math(words) {
                hits.extend(sum(words));
            }
            hits.extend(commands(words).into_iter().take(1));
            hits.extend(web(o, words));
        }
        hits
    }

    fn programs(&self, words: &str, sloppy: bool) -> Vec<Hit> {
        let now = history::now_secs();
        let often = |i: usize| self.history.score(&self.apps[i].id, now);
        let mut found = desktop::search_ranked(&self.apps, words, often);
        if sloppy {
            let near = (0..self.apps.len())
                .filter(|i| !found.contains(i))
                .map(|i| (closeness(&self.apps[i].name, words), i))
                .filter(|(near, _)| *near >= NEAR);
            let mut near: Vec<_> = near.collect();
            near.sort_by(|a, b| b.0.total_cmp(&a.0));
            found.extend(near.into_iter().map(|(_, i)| i));
        }
        let hits = found.into_iter().take(MOST);
        hits.map(|i| app_hit(&self.apps[i])).collect()
    }

    fn actions(&self, o: &Options, words: &str, all: bool) -> Vec<Hit> {
        let prefix = o.text(Topic::Action.option());
        let (name, argument) = words.split_once(' ').unwrap_or((words, ""));
        let (low, argument) = (name.to_lowercase(), argument.trim());
        // Without its prefix only the session's: `dark` is often a name.
        let named = |known: &str| all && (known.starts_with(&low) || known == low);
        let hit = |known: &str, glyph, deed| Hit {
            kind: Topic::Action,
            name: match argument {
                "" => format!("{prefix}{known}"),
                argument => format!("{prefix}{known} {argument}"),
            },
            about: String::new(),
            verb: text("Run", "Çalıştır"),
            mark: Mark::Glyph(glyph),
            deed,
            more: Vec::new(),
        };
        let orders = ORDERS.iter().filter(|(known, _)| named(known));
        let orders = orders.map(|(known, order)| Hit {
            about: order_about(*order).into(),
            ..hit(
                known,
                order_mark(*order),
                Deed::Order(*order, argument.to_owned()),
            )
        });
        let scripts = self.scripts.iter().filter(|(known, _)| named(known));
        let scripts = scripts.map(|(known, path)| {
            let deed = Deed::Script(path.clone(), argument.to_owned());
            hit(known, symbolic::CODE, deed)
        });
        let whole = words.trim().to_lowercase();
        let session = SESSION.iter().filter(|(action, known)| {
            let label = action.label().to_lowercase();
            if whole.is_empty() {
                return all;
            }
            label.contains(&whole)
                || whole.len() > 1 && known.split(' ').any(|w| w.starts_with(whole.as_str()))
        });
        let session = session.map(|(action, _)| session_hit(*action));
        orders.chain(scripts).chain(session).collect()
    }

    fn clipboard(&self, o: &Options, words: &str) -> Vec<Hit> {
        let low = words.to_lowercase();
        let keywords = |key: &str| -> Vec<String> {
            let list = o.strings(key).filter(|w| !w.is_empty());
            list.map(str::to_lowercase).collect()
        };
        let network = self.network.to_lowercase();
        let careful = o.enabled("workSafety.enable.clipboard")
            && keywords("workSafety.triggerCondition.networkNameKeywords")
                .iter()
                .any(|word| network.contains(word));
        let links = if careful {
            keywords("workSafety.triggerCondition.linkKeywords")
        } else {
            Vec::new()
        };
        let unsafe_link = |clip: Option<&Clip>| match clip.map(|c| &c.content) {
            Some(Content::Text { text }) => {
                let text = text.to_lowercase();
                links.iter().any(|word| text.contains(word))
            }
            _ => false,
        };
        let clips = self.clips.iter().enumerate();
        let clips = clips.filter_map(|(i, clip)| {
            let mark = match &clip.content {
                Content::Text { text } => {
                    if !low.is_empty() && !text.to_lowercase().contains(&low) {
                        return None;
                    }
                    Mark::Glyph(symbolic::COPY)
                }
                Content::Image { .. } if !low.is_empty() => return None,
                // Copied next to such a link, it is likely from there.
                Content::Image { .. }
                    if unsafe_link(i.checked_sub(1).and_then(|i| self.clips.get(i)))
                        || unsafe_link(self.clips.get(i + 1)) =>
                {
                    Mark::Glyph(symbolic::EYE_OFF)
                }
                Content::Image { file, .. } => Mark::Picture(clips::picture(file)),
            };
            let forget = More {
                name: text("Delete", "Sil").into(),
                mark: Mark::Glyph(symbolic::TRASH),
                deed: Deed::ForgetClip(clip.id),
            };
            Some(Hit {
                kind: Topic::Clip,
                name: clip.line(200),
                about: String::new(),
                verb: text("Copy", "Kopyala"),
                mark,
                deed: Deed::Clip(clip.clone()),
                more: vec![forget],
            })
        });
        clips.take(MOST).collect()
    }
}

fn session_hit(action: SessionAction) -> Hit {
    Hit {
        kind: Topic::Action,
        name: action.label().into(),
        about: String::new(),
        verb: text("Run", "Çalıştır"),
        mark: Mark::Glyph(session_mark(action)),
        deed: Deed::Order(Order::Session(action), String::new()),
        more: Vec::new(),
    }
}

/// What ends or interrupts the session.
pub fn session_hits() -> Vec<Hit> {
    SESSION.map(|(action, _)| session_hit(action)).into()
}

pub fn app_hit(app: &DesktopEntry) -> Hit {
    let about = app.comment.as_deref().or(app.generic_name.as_deref());
    let icon = app.icon.clone().unwrap_or_default();
    let more = app.actions.iter().enumerate().map(|(i, action)| More {
        name: action.name.clone(),
        mark: action
            .icon
            .clone()
            .map_or(Mark::Glyph(symbolic::OPEN), Mark::Icon),
        deed: Deed::OpenWith(app.id.clone(), i),
    });
    Hit {
        kind: Topic::App,
        name: app.name.clone(),
        about: about.unwrap_or_default().to_owned(),
        verb: text("Open", "Aç"),
        mark: Mark::Icon(icon),
        deed: Deed::Open(app.id.clone()),
        more: more.collect(),
    }
}

fn sum(words: &str) -> Option<Hit> {
    let value = calc::format(calc::evaluate(words)?);
    Some(Hit {
        kind: Topic::Sum,
        name: value.clone(),
        about: words.to_owned(),
        verb: text("Copy", "Kopyala"),
        mark: Mark::Glyph(symbolic::EQUALS),
        deed: Deed::Copy(value),
        more: Vec::new(),
    })
}

/// As it is, and in a terminal that shows what it says.
fn commands(words: &str) -> Vec<Hit> {
    if words.is_empty() {
        return Vec::new();
    }
    // It asks for a password.
    let asks = words.starts_with("sudo ");
    let hit = |terminal| Hit {
        kind: Topic::Command,
        name: words.to_owned(),
        about: if terminal {
            text("In the terminal", "Terminalde").into()
        } else {
            String::new()
        },
        verb: text("Run", "Çalıştır"),
        mark: Mark::Glyph(symbolic::TERMINAL),
        deed: Deed::Run {
            command: words.to_owned(),
            terminal,
        },
        more: Vec::new(),
    };
    if asks {
        vec![hit(true)]
    } else {
        vec![hit(false), hit(true)]
    }
}

fn web(o: &Options, words: &str) -> Option<Hit> {
    let base = o.text("search.engineBaseUrl");
    if words.is_empty() || !(base.starts_with("https://") || base.starts_with("http://")) {
        return None;
    }
    let mut terms = words.to_owned();
    let plain = |site: &&str| {
        let good = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-');
        !site.is_empty() && site.bytes().all(good)
    };
    for site in o.strings("search.excludedSites").filter(plain) {
        terms.push_str(" -site:");
        terms.push_str(site);
    }
    Some(Hit {
        kind: Topic::Web,
        name: words.to_owned(),
        about: String::new(),
        verb: text("Search", "Ara"),
        mark: Mark::Glyph(symbolic::SEARCH),
        deed: Deed::Web(format!("{base}{}", encode(&terms))),
        more: Vec::new(),
    })
}

fn emoji(words: &str, sloppy: bool) -> Vec<Hit> {
    let low = words.to_lowercase();
    let terms: Vec<&str> = low.split_whitespace().collect();
    let names = usize::from(crate::locale::turkish());
    let score = |emoji: &Emoji| {
        if terms.is_empty() {
            return Some(0.);
        }
        // In the language of the shell first.
        let best = [names, 1 - names].map(|i| {
            let (name, known) = (emoji.names[i], emoji.words[i]);
            let begins = |text: &str, term: &str| text.split(' ').any(|w| w.starts_with(term));
            let points = if name == low {
                100.
            } else if name.starts_with(&low) {
                90.
            } else if terms.iter().all(|t| begins(name, t)) {
                80.
            } else if terms.iter().all(|t| begins(name, t) || begins(known, t)) {
                60.
            } else if name.contains(&low) {
                40.
            } else if sloppy && closeness(name, &low) >= NEAR {
                30. * closeness(name, &low)
            } else {
                return 0.;
            };
            // Of two that fit, the shorter name says more.
            points - name.len() as f64 / 20. - if i == names { 0. } else { 5. }
        });
        let best = best[0].max(best[1]);
        (best > 0.).then_some(best)
    };
    let found = EMOJI.iter().filter_map(|e| Some((score(e)?, e)));
    let mut found: Vec<_> = found.collect();
    // Keeps the order of those that are as good.
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let hits = found.into_iter().take(MOST).map(|(_, emoji)| Hit {
        kind: Topic::Emoji,
        name: emoji.names[names].to_owned(),
        about: String::new(),
        verb: text("Copy", "Kopyala"),
        mark: Mark::Text(emoji.picture.to_owned()),
        deed: Deed::Copy(emoji.picture.to_owned()),
        more: Vec::new(),
    });
    hits.collect()
}

async fn blocking(
    work: impl FnOnce() -> std::io::Result<()> + Send + 'static,
) -> Result<(), String> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|e| e.to_string())?.map_err(|e| e.to_string())
}

async fn follow(order: Order, what: String, lock: &str) -> Result<(), String> {
    let panel = |command: &str| ipc::send("panel", command).map_err(|e| e.to_string());
    match order {
        Order::Accent => {
            let color = match what.trim_start_matches('#') {
                "" => String::new(),
                hex => format!("#{hex}"),
            };
            blocking(move || {
                Options::save("appearance.palette.accentColor", color.into()).map(drop)
            })
            .await?;
            crate::dbus::shell::emit_reload().await
        }
        Order::Dark => services::set_dark(true).await,
        Order::Light => services::set_dark(false).await,
        Order::RandomWallpaper => panel("wallpaper-random"),
        Order::WebWallpaper => panel("wallpaper-web"),
        Order::Wallpaper => panel("wallpaper-selector"),
        Order::Todo if what.is_empty() => Ok(()),
        Order::Todo => {
            let add = move |list: &mut Vec<services::Todo>| {
                list.push(services::Todo {
                    content: what,
                    done: false,
                });
            };
            blocking(move || services::edit_todos(add).map(drop)).await
        }
        Order::WipeClipboard => {
            launch::spawn_shell("koon-clip --clear", None).map_err(|e| e.to_string())
        }
        Order::Session(action) => session::perform(action, lock).await,
        Order::Paste => Ok(()),
    }
}

/// `3` or `3i`: the last three texts or pictures, the oldest first.
fn last_clips(clips: &[Clip], which: &str) -> Vec<Clip> {
    let (count, pictures) = match which.strip_suffix('i') {
        Some(count) => (count, true),
        None => (which, false),
    };
    let count = count.parse().unwrap_or(1).min(20);
    let fits = |clip: &&Clip| matches!(clip.content, Content::Image { .. }) == pictures;
    let mut last: Vec<Clip> = clips.iter().filter(fits).take(count).cloned().collect();
    last.reverse();
    last
}

/// Copies them one after the other and presses Ctrl+V each time.
async fn paste(clips: Vec<Clip>) -> Result<(), String> {
    const CONTROL: u32 = 29;
    const V: u32 = 47;
    if clips.is_empty() {
        return Ok(());
    }
    let keys = tokio::task::spawn_blocking(|| VirtualKeys::open("us")).await;
    let keys = keys.map_err(|e| e.to_string())??;
    for clip in clips {
        clip.copy().map_err(|e| e.to_string())?;
        // The window below has the keyboard again, and `wl-copy` the text.
        tokio::time::sleep(Duration::from_millis(200)).await;
        keys.press(CONTROL);
        keys.modifiers(modifier::CONTROL);
        keys.press(V);
        tokio::time::sleep(Duration::from_millis(20)).await;
        keys.release(V);
        keys.release(CONTROL);
        keys.modifiers(0);
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    Ok(())
}

/// What is still taken for the same word.
const NEAR: f64 = 0.6;

/// How much two texts have in common, from 0 to 1, by the letters that would
/// have to change. Counts for the best word of `name`.
fn closeness(name: &str, typed: &str) -> f64 {
    let typed: Vec<char> = typed.to_lowercase().chars().take(40).collect();
    if typed.len() < 3 {
        return 0.;
    }
    let near = |word: &str| {
        let word: Vec<char> = word.to_lowercase().chars().take(40).collect();
        let longer = word.len().max(typed.len()).max(1);
        1. - changes(&word, &typed) as f64 / longer as f64
    };
    name.split(|c: char| !c.is_alphanumeric())
        .chain([name])
        .map(near)
        .fold(0., f64::max)
}

/// The Levenshtein distance.
fn changes(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let change = corner + usize::from(x != y);
            corner = row[j + 1];
            row[j + 1] = change.min(row[j] + 1).min(corner + 1);
        }
    }
    row[b.len()]
}

fn order_mark(order: Order) -> &'static [u8] {
    match order {
        Order::Accent => symbolic::PALETTE,
        Order::Dark => symbolic::MOON,
        Order::Light => symbolic::SUN,
        Order::RandomWallpaper | Order::WebWallpaper => symbolic::SHUFFLE,
        Order::Wallpaper => symbolic::WALLPAPER,
        Order::Todo => symbolic::TODO,
        Order::Paste => symbolic::COPY,
        Order::WipeClipboard => symbolic::TRASH,
        Order::Session(action) => session_mark(action),
    }
}

fn session_mark(action: SessionAction) -> &'static [u8] {
    match action {
        SessionAction::Lock => symbolic::LOCK,
        SessionAction::Logout => symbolic::LOGOUT,
        SessionAction::Suspend => symbolic::SUSPEND,
        SessionAction::Hibernate => symbolic::DISK,
        SessionAction::Reboot | SessionAction::Firmware => symbolic::RESTART,
        SessionAction::PowerOff => symbolic::POWER,
    }
}

fn order_about(order: Order) -> &'static str {
    match order {
        Order::Accent => text(
            "#rrggbb, or nothing for the colour of the wallpaper",
            "#rrggbb ya da duvar kâğıdının rengi için boş",
        ),
        Order::Dark => text("Dark colours", "Koyu renkler"),
        Order::Light => text("Light colours", "Açık renkler"),
        Order::RandomWallpaper => text(
            "Another of your wallpapers",
            "Duvar kâğıtlarından bir başkası",
        ),
        Order::WebWallpaper => text("A new one from Konachan", "Konachan'dan yeni bir tane"),
        Order::Wallpaper => text("Choose a wallpaper", "Duvar kâğıdı seç"),
        Order::Todo => text(
            "Adds what follows to the list",
            "Ardından yazılanı listeye ekler",
        ),
        Order::Paste => text(
            "How many of the last ones, 4i for pictures",
            "Son kaç tanesi, resimler için 4i",
        ),
        Order::WipeClipboard => text("Forgets what was copied", "Kopyalananları unutur"),
        Order::Session(_) => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::AppAction;

    fn library() -> Library {
        crate::locale::set_language("en");
        let app = |name: &str| DesktopEntry {
            id: format!("{}.desktop", name.to_lowercase()),
            name: name.into(),
            icon: Some(name.to_lowercase()),
            ..DesktopEntry::default()
        };
        let mut apps = vec![app("Files"), app("Firefox"), app("Terminal")];
        apps[1].actions.push(AppAction {
            name: "New Private Window".into(),
            icon: None,
            exec: "firefox --private-window".into(),
        });
        let clip = |id, content| Clip {
            id,
            content,
            pinned: false,
        };
        let copied = |text: &str| Content::Text { text: text.into() };
        Library {
            apps,
            scripts: vec![("backup".into(), "/home/deniz/backup.sh".into())],
            clips: vec![
                clip(3, copied("https://rule34.example/1")),
                clip(
                    2,
                    Content::Image {
                        file: "a.png".into(),
                        width: 9,
                        height: 9,
                    },
                ),
                clip(1, copied("Hello there")),
            ],
            network: "Guest".into(),
            ..Library::default()
        }
    }

    fn names(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.name.as_str()).collect()
    }

    #[test]
    fn programs_come_first() {
        let (o, all) = (Options::default(), library());
        assert!(all.find(&o, "  ", true).is_empty());
        let hits = all.find(&o, "fire", true);
        let kinds: Vec<_> = hits.iter().map(|h| h.kind).collect();
        assert_eq!(kinds, [Topic::App, Topic::Command, Topic::Web]);
        assert_eq!(hits[0].deed, Deed::Open("firefox.desktop".into()));
        assert_eq!(
            hits[0].more[0].deed,
            Deed::OpenWith("firefox.desktop".into(), 0)
        );
        assert_eq!(all.find(&o, "fire", false).len(), 1);
        let few = o.with(
            "search.prefix.showDefaultActionsWithoutPrefix",
            false.into(),
        );
        assert_eq!(names(&all.find(&few, "fire", true)), ["Firefox"]);
        // The session's actions need no prefix.
        assert_eq!(all.find(&few, "shut", true)[0].name, "Shut Down");
        assert!(all.find(&few, "dark", true).is_empty());
    }

    #[test]
    fn a_prefix_says_what_is_meant() {
        let (o, all) = (Options::default(), library());
        assert_eq!(names(&all.find(&o, "> f", true)), ["Files", "Firefox"]);
        assert_eq!(all.find(&o, ">", true).len(), 3);
        let sum = all.find(&o, "=2+2", true);
        assert_eq!((names(&sum), sum[0].kind), (vec!["4"], Topic::Sum));
        assert_eq!(all.find(&o, "128 * 4", true)[0].name, "512");
        let run = all.find(&o, "$htop", true);
        assert_eq!(
            run[1].deed,
            Deed::Run {
                command: "htop".into(),
                terminal: true
            }
        );
        assert_eq!(all.find(&o, "$sudo ls", true).len(), 1);
        assert_eq!(
            all.find(&o, "?a b", true)[0].deed,
            Deed::Web(
                "https://www.google.com/search?q=a%20b%20-site%3Aquora.com%20-site%3Afacebook.com"
                    .into()
            )
        );
        let other = o.with("search.prefix.math", "calc ".into());
        assert_eq!(all.find(&other, "calc 1+2", true)[0].name, "3");
    }

    #[test]
    fn actions_take_what_follows() {
        let (o, all) = (Options::default(), library());
        assert_eq!(all.find(&o, "/", true).len(), 9 + 1 + 6);
        let todo = all.find(&o, "/todo buy milk", true);
        assert_eq!(names(&todo), ["/todo buy milk"]);
        assert_eq!(todo[0].deed, Deed::Order(Order::Todo, "buy milk".into()));
        let script = &all.find(&o, "/back now", true)[0];
        assert_eq!(
            script.deed,
            Deed::Script("/home/deniz/backup.sh".into(), "now".into())
        );
    }

    #[test]
    fn the_clipboard_is_careful_where_others_look() {
        let (o, all) = (Options::default(), library());
        let hits = all.find(&o, ";", true);
        assert_eq!((hits.len(), hits[0].kind_name().as_str()), (3, "#3"));
        assert!(matches!(hits[1].mark, Mark::Picture(_)));
        assert_eq!(names(&all.find(&o, ";hello", true)), ["Hello there"]);
        let o = o.with("workSafety.enable.clipboard", true.into());
        assert!(matches!(all.find(&o, ";", true)[1].mark, Mark::Glyph(_)));
        let home = Library {
            network: "Home".into(),
            ..all
        };
        assert!(matches!(home.find(&o, ";", true)[1].mark, Mark::Picture(_)));
    }

    #[test]
    fn emoji_are_found_in_both_languages() {
        let (o, all) = (Options::default(), library());
        assert!(EMOJI.len() > 1800);
        let first = |query: &str| all.find(&o, query, true)[0].deed.clone();
        assert_eq!(first(":rocket"), Deed::Copy("🚀".into()));
        assert_eq!(first(":roket"), Deed::Copy("🚀".into()));
        assert_eq!(first(":"), Deed::Copy("😀".into()));
        assert!(all.find(&o, ":zzzz", true).is_empty());
    }

    #[test]
    fn the_last_clips_are_pasted_in_their_order() {
        let copied = library().clips;
        let ids = |which| last_clips(&copied, which).iter().map(|c| c.id).collect();
        let (texts, pictures, one): (Vec<u64>, Vec<u64>, Vec<u64>) = (ids("2"), ids("4i"), ids(""));
        assert_eq!((texts, pictures, one), (vec![1, 3], vec![2], vec![3]));
    }

    #[test]
    fn sloppy_forgives_a_typo() {
        let (o, all) = (Options::default(), library());
        assert!(all.find(&o, ">ferifox", true).is_empty());
        let o = o.with("search.sloppy", true.into());
        assert_eq!(names(&all.find(&o, ">ferifox", true)), ["Firefox"]);
        assert_eq!(changes(&['a', 'b', 'c'], &['a', 'c']), 1);
    }
}
