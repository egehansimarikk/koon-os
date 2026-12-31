//! System tray: the StatusNotifierItem (SNI) protocol on the session bus.
//!
//! [`stream`] makes the calling process the tray *host*:
//!
//! 1. It serves `org.kde.StatusNotifierWatcher` at [`WATCHER_PATH`] and
//!    tries to own [`WATCHER_NAME`]. Background apps (Steam, Discord,
//!    Tailscale, VPN clients, anything using libappindicator / KStatusNotifierItem)
//!    call `RegisterStatusNotifierItem` on it.
//! 2. If another watcher already owns the name (e.g. a second panel), it
//!    registers as a host with that watcher instead and mirrors its list;
//!    when that watcher goes away it takes over.
//! 3. Each registered item's `org.kde.StatusNotifierItem` properties (icon,
//!    title, status, menu) are read with one `GetAll`; item signals
//!    (`NewIcon`, `NewStatus`, …) trigger a re-read of that item, and items
//!    disappear when their owner leaves the bus.
//!
//! An app may register before its object answers (Wine's tray bridge does):
//! such an item is read again after each of [`RETRIES`]. One whose owner has
//! left the bus is forgotten instead, whether or not a signal said so.
//!
//! Every change yields a fresh [`TrayEvent::Items`] snapshot. Watcher
//! method calls reach the host loop through a `tokio::sync::mpsc` channel.
//!
//! Interaction: [`activate`] (left click), [`secondary_activate`] (middle
//! click), [`context_menu`] (app-drawn menu) and the `com.canonical.dbusmenu`
//! helpers [`menu`] / [`menu_clicked`] for menus the shell draws itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::stream::{self, BoxStream};
use futures::{SinkExt, Stream, StreamExt};
use tokio::sync::{Mutex, mpsc};
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{MatchRule, MessageStream};

use super::{drain, proxy, session_bus, static_path};
use crate::icons;
use crate::pictures::{self, Pixels};

/// Well-known name of the watcher service.
pub const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
/// Object path of the watcher.
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";
const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
const MENU_IFACE: &str = "com.canonical.dbusmenu";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
/// Path used when an app registers with a bus name only.
const DEFAULT_ITEM_PATH: &str = "/StatusNotifierItem";
/// Upper bound for any call into an app: a hung app must not stall the tray.
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// Pauses before an item that could not be read is read again. After the last
/// one only a signal of the item or a new registration does it.
const RETRIES: [Duration; 6] = [
    Duration::from_millis(250),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];
/// Pixel size icons are resolved at (the panel draws them at 16–18 px; this
/// leaves headroom for HiDPI).
const ICON_PX: u16 = 32;

/// `Status` property of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ItemStatus {
    /// Nothing to report; hosts may hide the item.
    Passive,
    #[default]
    Active,
    /// Wants the user's attention (shows the attention icon if it has one).
    NeedsAttention,
}

impl ItemStatus {
    fn parse(s: &str) -> Self {
        match s {
            "Passive" => ItemStatus::Passive,
            "NeedsAttention" => ItemStatus::NeedsAttention,
            _ => ItemStatus::Active,
        }
    }
}

/// One tray icon, ready to render.
#[derive(Debug, Clone)]
pub struct TrayItem {
    /// Stable identity: bus name + object path.
    pub key: String,
    /// Bus name the item lives on (unique or well-known).
    pub bus: String,
    /// Object path of the `org.kde.StatusNotifierItem` object.
    pub path: String,
    /// Application id (`Id`), e.g. `steam`.
    pub id: String,
    /// Human-readable name (`Title`, falling back to the tooltip / id).
    pub title: String,
    pub status: ItemStatus,
    /// A square of [`ICON_PX`] pixels; `None` if the item has no icon that
    /// can be drawn.
    pub icon: Option<Pixels>,
    /// Object path of the item's `com.canonical.dbusmenu` menu, if any.
    pub menu: Option<String>,
    /// The item only has a menu: a left click should open it too.
    pub item_is_menu: bool,
}

impl TrayItem {
    /// Nothing that is shown or used differs.
    fn same(&self, other: &Self) -> bool {
        let words = |i: &Self| {
            let texts = [&i.key, &i.bus, &i.path, &i.id, &i.title].map(String::clone);
            (texts, i.status, i.menu.clone(), i.item_is_menu)
        };
        let picture = |i: &Self| i.icon.as_ref().map(|p| (p.width(), p.height()));
        words(self) == words(other)
            && picture(self) == picture(other)
            && self.icon.as_ref().map(Pixels::as_bytes) == other.icon.as_ref().map(Pixels::as_bytes)
    }

    /// Whether the panel should show the item at all.
    pub fn visible(&self) -> bool {
        self.status != ItemStatus::Passive
    }
}

#[derive(Debug, Clone)]
pub enum TrayEvent {
    /// The current items, in registration order.
    Items(Arc<Vec<TrayItem>>),
    /// The tray could not start (no session bus…).
    Unavailable(String),
}

// ---------------------------------------------------------------------------
// Service strings
// ---------------------------------------------------------------------------

/// Split what an app passed to `RegisterStatusNotifierItem` into bus name
/// and object path. Three forms exist in the wild:
///
/// * a bus name (`org.kde.StatusNotifierItem-1234-1`, `:1.42`) → default path;
/// * an object path (libappindicator / Ayatana) → the caller's bus name;
/// * `bus/path` (how watchers list items in `RegisteredStatusNotifierItems`).
pub fn parse_service(service: &str, sender: &str) -> (String, String) {
    if service.starts_with('/') {
        (sender.to_string(), service.to_string())
    } else if let Some((bus, path)) = service.split_once('/') {
        (bus.to_string(), format!("/{path}"))
    } else {
        (service.to_string(), DEFAULT_ITEM_PATH.to_string())
    }
}

fn item_key(bus: &str, path: &str) -> String {
    format!("{bus}{path}")
}

// ---------------------------------------------------------------------------
// org.kde.StatusNotifierWatcher
// ---------------------------------------------------------------------------

// Bind registrations to the unique owner, even before GetAll finishes.
#[derive(Clone)]
struct Registration {
    bus: String,
    path: String,
    owner: String,
}

type Registry = Arc<Mutex<Vec<Registration>>>;

#[derive(PartialEq)]
enum Trigger {
    /// The list of registered items may have changed.
    List,
    /// An item emitted a signal or its service registered again.
    ItemChanged(String),
    /// A bus name lost its owner.
    NameGone(String, String),
}

struct Watcher {
    registry: Registry,
    tx: mpsc::UnboundedSender<Trigger>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let (bus, path) = parse_service(service, &sender);
        if ObjectPath::try_from(path.as_str()).is_err() {
            return;
        }
        // Serialize the owner lookup with NameOwnerChanged. A disconnect
        // before the lookup fails it, a later one removes this exact owner.
        let mut reg = self.registry.lock().await;
        let Some(owner) = name_owner(emitter.connection(), &bus).await else {
            log::debug!("tray: ignoring unowned {bus}{path}");
            return;
        };
        let key = item_key(&bus, &path);
        // Registered by its unique and by a well-known name, it is one object.
        let known = |r: &&mut Registration| r.path == path && (r.bus == bus || r.owner == owner);
        let sender = owner.clone();
        let added = if let Some(old) = reg.iter_mut().find(known) {
            let replaced = old.owner != owner;
            old.owner = owner;
            replaced
        } else {
            reg.push(Registration {
                bus: bus.clone(),
                path,
                owner,
            });
            true
        };
        if !added {
            // A bridge can re-register the same object after publishing its icon.
            let _ = self.tx.send(Trigger::ItemChanged(sender));
        } else {
            log::debug!("tray: registered {key}");
            let _ = Self::status_notifier_item_registered(&emitter, &key).await;
            let _ = self.tx.send(Trigger::List);
        }
    }

    /// We are the host; other hosts are accepted but not tracked.
    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    async fn registered_status_notifier_items(&self) -> Vec<String> {
        self.registry
            .lock()
            .await
            .iter()
            .map(|r| item_key(&r.bus, &r.path))
            .collect()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

// ---------------------------------------------------------------------------
// Host loop
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// We own `org.kde.StatusNotifierWatcher`.
    Watcher,
    /// Another process does; we mirror its list.
    Host,
}

enum Exit {
    /// The subscription was dropped.
    Closed,
    /// Host mode: the external watcher left; try to become the watcher.
    WatcherGone,
}

struct Entry {
    bus: String,
    path: String,
    /// Unique name owning `bus` (signals are sent from it).
    owner: String,
    /// `None` until it could be read.
    item: Option<TrayItem>,
    /// How often it could not.
    failures: usize,
}

impl Entry {
    /// Reads the item and says whether what is shown changes. An item that is
    /// not ready is read again later, through `tx`.
    async fn read(
        &mut self,
        conn: &zbus::Connection,
        tx: &mpsc::UnboundedSender<Trigger>,
    ) -> Result<bool, Gone> {
        match fetch_item(conn, &self.owner, &self.path).await {
            Ok(item) => {
                let item = TrayItem {
                    key: item_key(&self.bus, &self.path),
                    ..item
                };
                self.failures = 0;
                let changed = !self.item.as_ref().is_some_and(|old| old.same(&item));
                self.item = Some(item);
                Ok(changed)
            }
            Err(Unread::Gone) => Err(Gone),
            // What is known of it stays.
            Err(Unread::Busy) => {
                if let Some(&pause) = RETRIES.get(self.failures) {
                    self.failures += 1;
                    let (tx, owner) = (tx.clone(), self.owner.clone());
                    tokio::spawn(async move {
                        tokio::time::sleep(pause).await;
                        let _ = tx.send(Trigger::ItemChanged(owner));
                    });
                }
                Ok(false)
            }
        }
    }
}

/// The owner of an item has left the bus.
struct Gone;

/// Why an item could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unread {
    /// Nobody owns its name any more.
    Gone,
    /// The app is slow, or its object is not there yet.
    Busy,
}

impl From<&zbus::Error> for Unread {
    fn from(err: &zbus::Error) -> Self {
        let name = match err {
            zbus::Error::MethodError(name, ..) => name.as_str(),
            zbus::Error::FDO(err) => match **err {
                zbus::fdo::Error::ServiceUnknown(_) | zbus::fdo::Error::NameHasNoOwner(_) => {
                    return Unread::Gone;
                }
                _ => "",
            },
            _ => "",
        };
        match name {
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner" => Unread::Gone,
            _ => Unread::Busy,
        }
    }
}

/// Run the tray host and yield item snapshots.
pub fn stream() -> impl Stream<Item = TrayEvent> {
    crate::stream::channel(16, async |mut output| {
        loop {
            match run(&mut output).await {
                Ok(Exit::Closed) => return,
                Ok(Exit::WatcherGone) => {
                    log::info!("tray: external StatusNotifierWatcher left; taking over");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                Err(err) => {
                    log::warn!("system tray unavailable: {err}");
                    if output
                        .send(TrayEvent::Unavailable(err.to_string()))
                        .await
                        .is_err()
                    {
                        return;
                    }
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            }
        }
    })
}

async fn run(output: &mut futures::channel::mpsc::Sender<TrayEvent>) -> zbus::Result<Exit> {
    run_on(session_bus().await?, output).await
}

async fn run_on(
    conn: &zbus::Connection,
    output: &mut futures::channel::mpsc::Sender<TrayEvent>,
) -> zbus::Result<Exit> {
    let (tx, rx) = mpsc::unbounded_channel();
    let registry = Registry::default();

    // (Re)serve the watcher object; a previous round may have left one.
    let server = conn.object_server();
    let _ = server.remove::<Watcher, _>(WATCHER_PATH).await;
    server
        .at(
            WATCHER_PATH,
            Watcher {
                registry: registry.clone(),
                tx: tx.clone(),
            },
        )
        .await?;

    let mut triggers: Vec<BoxStream<'static, Trigger>> = Vec::new();
    triggers
        .push(stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|t| (t, rx)) }).boxed());

    // SNI NewIcon/NewStatus and standard property notifications both
    // invalidate the snapshot. Restrict PropertiesChanged to SNI objects.
    let signals = || MatchRule::builder().msg_type(zbus::message::Type::Signal);
    let item_rule = signals().interface(ITEM_IFACE)?.build();
    let properties_rule = signals()
        .interface(PROPERTIES_IFACE)?
        .member("PropertiesChanged")?
        .arg(0, ITEM_IFACE)?
        .build();
    for rule in [item_rule, properties_rule] {
        triggers.push(
            MessageStream::for_match_rule(rule, conn, Some(64))
                .await?
                .filter_map(|msg| {
                    let sender = msg
                        .ok()
                        .and_then(|m| m.header().sender().map(|s| s.to_string()));
                    futures::future::ready(sender.map(Trigger::ItemChanged))
                })
                .boxed(),
        );
    }

    let dbus = DBusProxy::new(conn).await?;
    triggers.push(
        dbus.receive_name_owner_changed()
            .await?
            .filter_map(|signal| {
                let gone = signal.args().ok().and_then(|a| {
                    a.old_owner()
                        .as_ref()
                        .map(|old| Trigger::NameGone(a.name().to_string(), old.to_string()))
                });
                futures::future::ready(gone)
            })
            .boxed(),
    );

    // Publish the watcher only after all match rules are installed.
    let mode = match conn
        .request_name_with_flags(WATCHER_NAME, RequestNameFlags::DoNotQueue.into())
        .await
    {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Mode::Watcher,
        Ok(_) | Err(zbus::Error::NameTaken) => Mode::Host,
        Err(err) => return Err(err),
    };

    match mode {
        Mode::Watcher => {
            log::info!("tray: serving {WATCHER_NAME}");
            let emitter = SignalEmitter::new(conn, WATCHER_PATH)?;
            let _ = Watcher::status_notifier_host_registered(&emitter).await;
        }
        Mode::Host => {
            log::info!("tray: {WATCHER_NAME} is owned elsewhere; running as host only");
            let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
            let _ = conn.request_name(host.as_str()).await;
            let watcher =
                proxy(conn, WATCHER_NAME, static_path(WATCHER_PATH), WATCHER_IFACE).await?;
            let _ = watcher
                .call_method("RegisterStatusNotifierHost", &(host.as_str(),))
                .await;
            let rule = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(WATCHER_IFACE)?
                .build();
            triggers.push(
                MessageStream::for_match_rule(rule, conn, Some(32))
                    .await?
                    .map(|_| Trigger::List)
                    .boxed(),
            );
        }
    }

    let mut triggers = drain(stream::select_all(triggers).boxed());
    let mut entries: Vec<Entry> = Vec::new();
    let mut next = Some(Trigger::List);

    loop {
        let Some(trigger) = next.take() else {
            match triggers.next().await {
                Some(t) => next = Some(t),
                None => return Ok(Exit::Closed),
            }
            continue;
        };
        match trigger {
            Trigger::List => {
                let registered = match mode {
                    Mode::Watcher => registry.lock().await.clone(),
                    Mode::Host => external_items(conn).await,
                };
                let old = std::mem::take(&mut entries);
                let gone;
                (entries, gone) = sync_entries(conn, &tx, old, registered).await;
                if mode == Mode::Watcher {
                    forget(conn, &registry, |r| gone.contains(&r.owner)).await?;
                }
            }
            Trigger::ItemChanged(sender) => {
                let mut changed = false;
                let mut gone = false;
                for entry in entries.iter_mut().filter(|e| e.owner == sender) {
                    match entry.read(conn, &tx).await {
                        Ok(differs) => changed |= differs,
                        Err(Gone) => gone = true,
                    }
                }
                if gone {
                    entries.retain(|e| e.owner != sender);
                    if mode == Mode::Watcher {
                        forget(conn, &registry, |r| r.owner == sender).await?;
                    }
                }
                if !changed && !gone {
                    continue;
                }
            }
            Trigger::NameGone(name, previous) => {
                if mode == Mode::Host && name == WATCHER_NAME {
                    return Ok(Exit::WatcherGone);
                }
                let gone =
                    |bus: &str, owner: &str| owner == previous && (bus == name || owner == name);
                if mode == Mode::Watcher {
                    forget(conn, &registry, |r| gone(&r.bus, &r.owner)).await?;
                }
                let before = entries.len();
                entries.retain(|e| !gone(&e.bus, &e.owner));
                if entries.len() == before {
                    continue; // unrelated name: nothing to publish
                }
            }
        }

        let items: Vec<TrayItem> = entries.iter().filter_map(|e| e.item.clone()).collect();
        if output
            .send(TrayEvent::Items(Arc::new(items)))
            .await
            .is_err()
        {
            return Ok(Exit::Closed);
        }
    }
}

/// Drops registrations and tells other hosts about it.
async fn forget(
    conn: &zbus::Connection,
    registry: &Registry,
    gone: impl Fn(&Registration) -> bool,
) -> zbus::Result<()> {
    let mut removed = Vec::new();
    registry.lock().await.retain(|r| {
        let gone = gone(r);
        if gone {
            removed.push(item_key(&r.bus, &r.path));
        }
        !gone
    });
    if removed.is_empty() {
        return Ok(());
    }
    let emitter = SignalEmitter::new(conn, WATCHER_PATH)?;
    for key in &removed {
        log::debug!("tray: unregistered {key}");
        let _ = Watcher::status_notifier_item_unregistered(&emitter, key).await;
    }
    Ok(())
}

/// `RegisteredStatusNotifierItems` of an external watcher.
async fn external_items(conn: &zbus::Connection) -> Vec<Registration> {
    let Ok(watcher) = proxy(conn, WATCHER_NAME, static_path(WATCHER_PATH), WATCHER_IFACE).await
    else {
        return Vec::new();
    };
    let list = watcher.get_property::<Vec<String>>("RegisteredStatusNotifierItems");
    let list = tokio::time::timeout(CALL_TIMEOUT, list)
        .await
        .unwrap_or_else(|_| Ok(Vec::new()))
        .unwrap_or_default();
    let mut live = Vec::new();
    for service in list {
        let (bus, path) = parse_service(&service, "");
        if let Some(owner) = name_owner(conn, &bus).await {
            live.push(Registration { bus, path, owner });
        }
    }
    live
}

/// Rebuild the entry list for `registered`, keeping already-known items and
/// fetching new ones. The second list has the owners that turned out dead.
async fn sync_entries(
    conn: &zbus::Connection,
    tx: &mpsc::UnboundedSender<Trigger>,
    mut old: Vec<Entry>,
    registered: Vec<Registration>,
) -> (Vec<Entry>, Vec<String>) {
    let mut out = Vec::with_capacity(registered.len());
    let mut gone = Vec::new();
    for Registration { bus, path, owner } in registered {
        let same = |e: &Entry| e.bus == bus && e.path == path && e.owner == owner;
        if let Some(pos) = old.iter().position(same) {
            // One that could not be read yet has its next try ahead.
            out.push(old.swap_remove(pos));
            continue;
        }
        let mut entry = Entry {
            bus,
            path,
            owner,
            item: None,
            failures: 0,
        };
        match entry.read(conn, tx).await {
            Ok(_) => out.push(entry),
            Err(Gone) => gone.push(entry.owner),
        }
    }
    (out, gone)
}

async fn name_owner(conn: &zbus::Connection, bus: &str) -> Option<String> {
    let dbus = DBusProxy::new(conn).await.ok()?;
    let name = zbus::names::BusName::try_from(bus).ok()?;
    let owner = tokio::time::timeout(CALL_TIMEOUT, dbus.get_name_owner(name))
        .await
        .ok()?
        .ok()?;
    Some(owner.to_string())
}

/// Read all properties of one item.
async fn fetch_item(conn: &zbus::Connection, bus: &str, path: &str) -> Result<TrayItem, Unread> {
    let read = async {
        let object = ObjectPath::try_from(path)?;
        let props = proxy(conn, bus, object, PROPERTIES_IFACE).await?;
        let reply = props.call_method("GetAll", &(ITEM_IFACE,)).await?;
        let map: HashMap<String, OwnedValue> = reply.body().deserialize()?;
        // Some libraries answer for an interface that is not there yet.
        if map.is_empty() {
            return Err(zbus::Error::InterfaceNotFound);
        }
        Ok(item_from_props(bus, path, &map))
    };
    match tokio::time::timeout(CALL_TIMEOUT, read).await {
        Ok(Ok(item)) => Ok(item),
        Ok(Err(err)) => {
            log::debug!("tray: cannot read {bus}{path}: {err}");
            Err(Unread::from(&err))
        }
        Err(_) => {
            log::debug!("tray: no reply from {bus}{path}");
            Err(Unread::Busy)
        }
    }
}

fn item_from_props(bus: &str, path: &str, map: &HashMap<String, OwnedValue>) -> TrayItem {
    let get = |key: &str| map.get(key).map(|v| unwrap_variant(v));
    let string = |key: &str| match get(key) {
        Some(Value::Str(s)) => s.to_string(),
        Some(Value::ObjectPath(p)) => p.to_string(),
        _ => String::new(),
    };

    let status = ItemStatus::parse(&string("Status"));
    let theme_path = string("IconThemePath");
    let attention = status == ItemStatus::NeedsAttention;
    let icon = [
        attention.then(|| icon_from_name(&string("AttentionIconName"), &theme_path)),
        attention.then(|| get("AttentionIconPixmap").and_then(icon_from_pixmaps)),
        Some(icon_from_name(&string("IconName"), &theme_path)),
        Some(get("IconPixmap").and_then(icon_from_pixmaps)),
    ]
    .into_iter()
    .flatten()
    .flatten()
    .next();

    let id = string("Id");
    let mut title = string("Title");
    if title.is_empty() {
        // ToolTip is (icon name, icon pixmaps, title, description).
        if let Some(Value::Structure(tip)) = get("ToolTip")
            && let Some(Value::Str(t)) = tip.fields().get(2)
        {
            title = t.to_string();
        }
    }
    if title.is_empty() {
        title = id.clone();
    }

    let menu = Some(string("Menu")).filter(|m| !m.is_empty() && m != "/");
    let item_is_menu = matches!(get("ItemIsMenu"), Some(Value::Bool(true)));

    TrayItem {
        key: item_key(bus, path),
        bus: bus.to_string(),
        path: path.to_string(),
        id,
        title,
        status,
        icon,
        menu,
        item_is_menu,
    }
}

/// Strip any number of `v` wrappers.
fn unwrap_variant<'a>(mut v: &'a Value<'a>) -> &'a Value<'a> {
    while let Value::Value(inner) = v {
        v = inner;
    }
    v
}

fn icon_from_name(name: &str, theme_path: &str) -> Option<Pixels> {
    pictures::icon_file(&resolve_icon_name(name, theme_path)?, ICON_PX.into())
}

/// `IconName` may be an absolute file, a name in the app's private
/// `IconThemePath`, or a name in the user's icon theme.
fn resolve_icon_name(name: &str, theme_path: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let as_path = Path::new(name);
    if as_path.is_absolute() {
        return icons::lookup_status(name, ICON_PX);
    }
    if !theme_path.is_empty()
        && let Some(found) = icons::lookup_in_dir(Path::new(theme_path), name, ICON_PX)
    {
        return Some(found);
    }
    icons::lookup_status(name, ICON_PX)
}

/// Pick the best `a(iiay)` pixmap and turn it into an icon.
fn icon_from_pixmaps(value: &Value<'_>) -> Option<Pixels> {
    let pixmaps = parse_pixmaps(value);
    let (w, h, argb) = best_pixmap(&pixmaps, ICON_PX as i32)?;
    let picture = pictures::from_rgba(w as u32, h as u32, argb_to_rgba(argb))?;
    Some(pictures::square(&picture, ICON_PX.into()))
}

/// Decode `a(iiay)`; malformed entries are skipped.
fn parse_pixmaps(value: &Value<'_>) -> Vec<(i32, i32, Vec<u8>)> {
    let Value::Array(list) = unwrap_variant(value) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let Value::Structure(st) = unwrap_variant(entry) else {
                return None;
            };
            let [Value::I32(w), Value::I32(h), Value::Array(bytes)] = st.fields() else {
                return None;
            };
            let data: Vec<u8> = bytes
                .iter()
                .filter_map(|b| match b {
                    Value::U8(b) => Some(*b),
                    _ => None,
                })
                .collect();
            let valid = *w > 0 && *h > 0 && data.len() == (*w as usize) * (*h as usize) * 4;
            valid.then_some((*w, *h, data))
        })
        .collect()
}

/// The smallest pixmap at least `target` wide, else the largest one.
fn best_pixmap(pixmaps: &[(i32, i32, Vec<u8>)], target: i32) -> Option<(i32, i32, &[u8])> {
    let big_enough = pixmaps.iter().filter(|p| p.0 >= target).min_by_key(|p| p.0);
    let chosen = big_enough.or_else(|| pixmaps.iter().max_by_key(|p| p.0))?;
    Some((chosen.0, chosen.1, chosen.2.as_slice()))
}

/// SNI pixmaps are ARGB32 in network byte order; pictures are RGBA8.
fn argb_to_rgba(argb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(argb.len());
    for [a, r, g, b] in argb.as_chunks::<4>().0 {
        out.extend_from_slice(&[*r, *g, *b, *a]);
    }
    out
}

// ---------------------------------------------------------------------------
// Item actions
// ---------------------------------------------------------------------------

async fn item_call<B>(bus: &str, path: &str, method: &str, body: B) -> Result<(), String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    let object = ObjectPath::try_from(path).map_err(|e| e.to_string())?;
    let p = proxy(conn, bus, object, ITEM_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(CALL_TIMEOUT, p.call_method(method, &body))
        .await
        .map_err(|_| format!("{method}: no reply from {bus}"))?
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Where the app is told that the click was. Wine's tray bridge moves its
/// window there and clicks on it, so with 0, 0 a menu would open in the corner
/// of the screen.
async fn pointer() -> (i32, i32) {
    crate::hyprland::ipc::cursor().await.unwrap_or_default()
}

/// Primary action (left click). Fails for menu-only items, which don't
/// implement `Activate`; open their menu instead.
pub async fn activate(bus: String, path: String) -> Result<(), String> {
    item_call(&bus, &path, "Activate", pointer().await).await
}

/// Secondary action (middle click).
pub async fn secondary_activate(bus: String, path: String) -> Result<(), String> {
    item_call(&bus, &path, "SecondaryActivate", pointer().await).await
}

/// Ask the app to show its own context menu (items without a dbusmenu).
pub async fn context_menu(bus: String, path: String) -> Result<(), String> {
    item_call(&bus, &path, "ContextMenu", pointer().await).await
}

// ---------------------------------------------------------------------------
// com.canonical.dbusmenu
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    Item,
    Separator,
    /// Heading of a submenu; its children follow with `depth + 1`.
    Submenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    None,
    Check(bool),
    Radio(bool),
}

/// One row of a flattened dbusmenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: i32,
    /// Label with `_` mnemonics removed.
    pub label: String,
    pub enabled: bool,
    pub kind: MenuKind,
    pub toggle: Toggle,
    /// Nesting level (0 = top level).
    pub depth: u8,
}

/// Fetch the item's menu, flattened (submenus become indented groups).
pub async fn menu(bus: String, menu_path: String) -> Result<Vec<MenuEntry>, String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    let object = ObjectPath::try_from(menu_path.as_str()).map_err(|e| e.to_string())?;
    let p = proxy(conn, &bus, object, MENU_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    // Electron and Qt apps fill menus lazily; the result doesn't matter.
    let _ = tokio::time::timeout(CALL_TIMEOUT, p.call_method("AboutToShow", &(0i32,))).await;
    let reply = tokio::time::timeout(
        CALL_TIMEOUT,
        p.call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new())),
    )
    .await
    .map_err(|_| format!("GetLayout: no reply from {bus}"))?
    .map_err(|e| e.to_string())?;
    type Layout = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));
    let (_revision, (_id, _props, children)): Layout =
        reply.body().deserialize().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for child in &children {
        flatten_menu(child, 0, &mut out);
    }
    Ok(tidy_separators(out))
}

/// Tell the app that entry `id` was clicked.
pub async fn menu_clicked(bus: String, menu_path: String, id: i32) -> Result<(), String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    let object = ObjectPath::try_from(menu_path.as_str()).map_err(|e| e.to_string())?;
    let p = proxy(conn, &bus, object, MENU_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    let body = (id, "clicked", Value::from(0i32), 0u32);
    tokio::time::timeout(CALL_TIMEOUT, p.call_method("Event", &body))
        .await
        .map_err(|_| format!("Event: no reply from {bus}"))?
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Append the `(ia{sv}av)` node `value` (and its children) to `out`.
fn flatten_menu(value: &Value<'_>, depth: u8, out: &mut Vec<MenuEntry>) {
    let Value::Structure(node) = unwrap_variant(value) else {
        return;
    };
    let [Value::I32(id), Value::Dict(props), Value::Array(children)] = node.fields() else {
        return;
    };
    let prop = |key: &str| {
        props.iter().find_map(|(k, v)| match k {
            Value::Str(k) if k.as_str() == key => Some(unwrap_variant(v)),
            _ => None,
        })
    };
    let string = |key: &str| match prop(key) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let flag = |key: &str| match prop(key) {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    if !flag("visible") {
        return;
    }
    let state = matches!(prop("toggle-state"), Some(Value::I32(1)));
    let toggle = match string("toggle-type").as_str() {
        "checkmark" => Toggle::Check(state),
        "radio" => Toggle::Radio(state),
        _ => Toggle::None,
    };
    let submenu = string("children-display") == "submenu" || !children.is_empty();
    let kind = if string("type") == "separator" {
        MenuKind::Separator
    } else if submenu {
        MenuKind::Submenu
    } else {
        MenuKind::Item
    };
    out.push(MenuEntry {
        id: *id,
        label: strip_mnemonic(&string("label")),
        enabled: flag("enabled"),
        kind,
        toggle,
        depth,
    });
    if kind == MenuKind::Submenu {
        for child in children.iter() {
            flatten_menu(child, depth.saturating_add(1), out);
        }
    }
}

/// Drop leading, trailing and repeated separators.
fn tidy_separators(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = Vec::with_capacity(entries.len());
    for e in entries {
        let sep = e.kind == MenuKind::Separator;
        if sep && out.last().is_none_or(|l| l.kind == MenuKind::Separator) {
            continue;
        }
        out.push(e);
    }
    while out.last().is_some_and(|l| l.kind == MenuKind::Separator) {
        out.pop();
    }
    out
}

/// `_Open` → `Open`, `Save __As` → `Save _As`.
fn strip_mnemonic(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{Array, Dict, Signature, StructureBuilder};

    #[test]
    fn parses_service_strings() {
        assert_eq!(
            parse_service("org.kde.StatusNotifierItem-12-1", ":1.5"),
            (
                "org.kde.StatusNotifierItem-12-1".into(),
                "/StatusNotifierItem".into()
            )
        );
        assert_eq!(
            parse_service("/org/ayatana/NotificationItem/steam", ":1.9"),
            (":1.9".into(), "/org/ayatana/NotificationItem/steam".into())
        );
        assert_eq!(
            parse_service(":1.9/org/ayatana/NotificationItem/x", ""),
            (":1.9".into(), "/org/ayatana/NotificationItem/x".into())
        );
    }

    #[test]
    fn converts_argb_to_rgba() {
        assert_eq!(
            argb_to_rgba(&[0xff, 1, 2, 3, 0x80, 4, 5, 6]),
            vec![1, 2, 3, 0xff, 4, 5, 6, 0x80]
        );
    }

    #[test]
    fn picks_pixmap_size() {
        let px = |w: i32| (w, w, vec![0u8; (w * w * 4) as usize]);
        let set = vec![px(16), px(64), px(48)];
        assert_eq!(best_pixmap(&set, 32).map(|p| p.0), Some(48));
        assert_eq!(best_pixmap(&[px(16), px(22)], 32).map(|p| p.0), Some(22));
        assert!(best_pixmap(&[], 32).is_none());
    }

    #[test]
    fn decodes_pixmap_values_and_skips_bad_ones() {
        let good = (2i32, 1i32, vec![0u8; 8]);
        let bad = (2i32, 2i32, vec![0u8; 3]);
        let value = Value::new(vec![good.clone(), bad]);
        assert_eq!(parse_pixmaps(&value), vec![good]);
    }

    #[test]
    fn xembed_pixmap_without_name_or_menu_survives_icon_and_status_changes() {
        let read = |side: i32, argb: [u8; 4], status: &str| {
            let pixels = vec![(side, side, argb.repeat((side * side) as usize))];
            let props = [
                ("IconName", Value::new("")),
                ("Status", Value::new(status)),
                ("IconPixmap", Value::new(pixels)),
            ]
            .map(|(key, value)| (key.to_owned(), OwnedValue::try_from(value).unwrap()));
            item_from_props(":1.42", DEFAULT_ITEM_PATH, &props.into())
        };
        let item = read(16, [255, 21, 42, 84], "Active");
        assert!(item.visible() && item.menu.is_none());
        let icon = item.icon.unwrap();
        assert_eq!((icon.width(), icon.height()), (32, 32));
        assert_eq!(&icon.as_bytes()[..4], &[21, 42, 84, 255]);

        let updated = read(32, [255, 1, 2, 3], "NeedsAttention");
        assert_eq!(updated.status, ItemStatus::NeedsAttention);
        assert_eq!(&updated.icon.unwrap().as_bytes()[..4], &[1, 2, 3, 255]);
    }

    #[test]
    fn strips_mnemonics() {
        assert_eq!(strip_mnemonic("_Quit"), "Quit");
        assert_eq!(strip_mnemonic("Save __As"), "Save _As");
    }

    fn node(
        id: i32,
        props: &[(&str, Value<'static>)],
        children: Vec<Value<'static>>,
    ) -> Value<'static> {
        let mut dict = Dict::new(&Signature::Str, &Signature::Variant);
        for (k, v) in props {
            dict.append(
                Value::from(k.to_string()),
                Value::Value(Box::new(v.clone())),
            )
            .unwrap();
        }
        let mut array = Array::new(&Signature::Variant);
        for c in children {
            array.append(Value::Value(Box::new(c))).unwrap();
        }
        Value::Structure(
            StructureBuilder::new()
                .add_field(id)
                .append_field(Value::Dict(dict))
                .append_field(Value::Array(array))
                .build()
                .unwrap(),
        )
    }

    #[test]
    fn flattens_menu_layout() {
        let sep = || node(9, &[("type", Value::from("separator"))], vec![]);
        let layout = vec![
            sep(),
            node(1, &[("label", Value::from("_Show"))], vec![]),
            node(
                2,
                &[
                    ("label", Value::from("Mode")),
                    ("children-display", Value::from("submenu")),
                ],
                vec![node(
                    3,
                    &[
                        ("label", Value::from("Fast")),
                        ("toggle-type", Value::from("radio")),
                        ("toggle-state", Value::from(1i32)),
                    ],
                    vec![],
                )],
            ),
            node(
                4,
                &[
                    ("label", Value::from("Hidden")),
                    ("visible", Value::from(false)),
                ],
                vec![],
            ),
            sep(),
            sep(),
            node(
                5,
                &[
                    ("label", Value::from("Quit")),
                    ("enabled", Value::from(false)),
                ],
                vec![],
            ),
            sep(),
        ];
        let mut out = Vec::new();
        for n in &layout {
            flatten_menu(n, 0, &mut out);
        }
        let out = tidy_separators(out);
        let summary: Vec<(i32, MenuKind, u8)> =
            out.iter().map(|e| (e.id, e.kind, e.depth)).collect();
        assert_eq!(
            summary,
            vec![
                (1, MenuKind::Item, 0),
                (2, MenuKind::Submenu, 0),
                (3, MenuKind::Item, 1),
                (9, MenuKind::Separator, 0),
                (5, MenuKind::Item, 0),
            ]
        );
        assert_eq!(out[0].label, "Show");
        assert_eq!(out[2].toggle, Toggle::Radio(true));
        assert!(!out[4].enabled);
    }
}

/// The host on a message bus of its own, never the one of the session.
#[cfg(test)]
mod bus_tests {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};

    use futures::channel::mpsc::Receiver;

    use super::*;

    const LIMIT: Duration = Duration::from_secs(10);

    struct Bus {
        daemon: Child,
        address: String,
    }

    impl Drop for Bus {
        fn drop(&mut self) {
            let _ = self.daemon.kill();
            let _ = self.daemon.wait();
        }
    }

    impl Bus {
        /// `None` without `dbus-daemon`.
        fn start() -> Option<Self> {
            let daemon = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn();
            let mut daemon = match daemon {
                Ok(daemon) => daemon,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    eprintln!("skipped: no dbus-daemon");
                    return None;
                }
                Err(err) => panic!("{err}"),
            };
            let mut lines = BufReader::new(daemon.stdout.take().unwrap()).lines();
            let address = lines.next().unwrap().unwrap();
            Some(Self { daemon, address })
        }

        async fn connect(&self) -> zbus::Connection {
            let builder = zbus::connection::Builder::address(self.address.as_str());
            builder.unwrap().build().await.unwrap()
        }

        /// Runs the host; its first report is an empty tray.
        async fn host(&self) -> Host {
            let conn = self.connect().await;
            let (mut tx, events) = futures::channel::mpsc::channel(16);
            let runner = tokio::spawn(async move {
                let _ = run_on(&conn, &mut tx).await;
            });
            let mut host = Host { events, runner };
            assert!(host.items().await.is_empty());
            host
        }
    }

    struct Host {
        events: Receiver<TrayEvent>,
        runner: tokio::task::JoinHandle<()>,
    }

    impl Drop for Host {
        fn drop(&mut self) {
            self.runner.abort();
        }
    }

    impl Host {
        async fn items(&mut self) -> Arc<Vec<TrayItem>> {
            match tokio::time::timeout(LIMIT, self.events.next()).await {
                Ok(Some(TrayEvent::Items(items))) => items,
                other => panic!("no snapshot: {other:?}"),
            }
        }

        /// No snapshot comes for a while.
        async fn stays_quiet(&mut self) {
            let next = tokio::time::timeout(Duration::from_millis(400), self.events.next());
            assert!(next.await.is_err(), "an unneeded snapshot");
        }
    }

    async fn watcher(conn: &zbus::Connection) -> zbus::Proxy<'_> {
        let path = static_path(WATCHER_PATH);
        let proxy = proxy(conn, WATCHER_NAME, path, WATCHER_IFACE).await;
        proxy.unwrap()
    }

    async fn register(conn: &zbus::Connection, service: &str) {
        let watcher = watcher(conn).await;
        let body = (service,);
        let call = watcher.call_method("RegisterStatusNotifierItem", &body);
        call.await.unwrap();
    }

    async fn registered(conn: &zbus::Connection) -> Vec<String> {
        let watcher = watcher(conn).await;
        let list = watcher.get_property("RegisteredStatusNotifierItems");
        list.await.unwrap()
    }

    /// An item like those of `xembedsniproxy`: no icon name, no menu, and a
    /// picture that may come later.
    struct Bridge(Arc<AtomicBool>);

    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl Bridge {
        #[zbus(property)]
        fn icon_name(&self) -> &str {
            ""
        }

        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
            if self.0.load(Ordering::Acquire) {
                vec![(1, 1, vec![255, 12, 34, 56])]
            } else {
                Vec::new()
            }
        }

        #[zbus(signal)]
        async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    }

    async fn serve(conn: &zbus::Connection, drawn: bool) -> Arc<AtomicBool> {
        let ready = Arc::new(AtomicBool::new(drawn));
        let server = conn.object_server();
        let bridge = Bridge(ready.clone());
        assert!(server.at(DEFAULT_ITEM_PATH, bridge).await.unwrap());
        ready
    }

    async fn new_icon(conn: &zbus::Connection) {
        let emitter = SignalEmitter::new(conn, DEFAULT_ITEM_PATH).unwrap();
        Bridge::new_icon(&emitter).await.unwrap();
    }

    fn first_pixel(item: &TrayItem) -> &[u8] {
        &item.icon.as_ref().unwrap().as_bytes()[..4]
    }

    #[tokio::test]
    async fn a_picture_may_come_late_and_an_item_leaves_with_its_owner() {
        let Some(bus) = Bus::start() else { return };
        let mut host = bus.host().await;
        let inspector = bus.connect().await;
        let app = bus.connect().await;
        let ready = serve(&app, false).await;
        let key = item_key(app.unique_name().unwrap(), DEFAULT_ITEM_PATH);

        register(&app, DEFAULT_ITEM_PATH).await;
        let items = host.items().await;
        assert!(items.len() == 1 && items[0].icon.is_none());
        assert_eq!(registered(&inspector).await, [key.as_str()]);

        ready.store(true, Ordering::Release);
        new_icon(&app).await;
        let items = host.items().await;
        assert_eq!(first_pixel(&items[0]), &[12, 34, 56, 255]);
        assert!(items[0].menu.is_none() && items[0].visible());

        app.close().await.unwrap();
        assert!(host.items().await.is_empty());
        assert!(registered(&inspector).await.is_empty());
        // Nobody will say again that this name has gone.
        register(&inspector, &key).await;
        assert!(registered(&inspector).await.is_empty());
    }

    /// Wine's bridge and some toolkits register before the object answers,
    /// and send no signal when it does.
    #[tokio::test]
    async fn an_item_that_is_not_ready_yet_is_read_again() {
        let Some(bus) = Bus::start() else { return };
        let mut host = bus.host().await;
        let app = bus.connect().await;
        // Something at the path, so calls are answered with an error.
        register(&app, DEFAULT_ITEM_PATH).await;
        assert!(host.items().await.is_empty(), "nothing to draw yet");
        serve(&app, true).await;
        let items = host.items().await;
        assert_eq!(first_pixel(&items[0]), &[12, 34, 56, 255]);
    }

    /// Once by its unique and once by its well-known name: one object.
    #[tokio::test]
    async fn an_item_with_two_names_is_shown_once() {
        let Some(bus) = Bus::start() else { return };
        let mut host = bus.host().await;
        let app = bus.connect().await;
        serve(&app, true).await;
        let name = "org.kde.StatusNotifierItem-7-1";
        app.request_name(name).await.unwrap();
        register(&app, name).await;
        assert_eq!(host.items().await.len(), 1);
        register(&app, DEFAULT_ITEM_PATH).await;
        host.stays_quiet().await;
        assert_eq!(
            registered(&app).await,
            [item_key(name, DEFAULT_ITEM_PATH)],
            "the name it came with"
        );
    }

    /// Each snapshot is a redraw of the bar.
    #[tokio::test]
    async fn only_changes_are_reported() {
        let Some(bus) = Bus::start() else { return };
        let mut host = bus.host().await;
        let app = bus.connect().await;
        serve(&app, true).await;
        // From someone who has not registered.
        new_icon(&app).await;
        host.stays_quiet().await;
        register(&app, DEFAULT_ITEM_PATH).await;
        assert_eq!(host.items().await.len(), 1);
        new_icon(&app).await;
        host.stays_quiet().await;
    }

    /// A name without an owner must be told apart from a slow app, also when
    /// `NameOwnerChanged` was missed.
    #[tokio::test]
    async fn a_dead_owner_is_not_a_busy_one() {
        let Some(bus) = Bus::start() else { return };
        let conn = bus.connect().await;
        let app = bus.connect().await;
        let owner = app.unique_name().unwrap().to_string();
        let read = async || fetch_item(&conn, &owner, DEFAULT_ITEM_PATH).await.err();
        assert_eq!(read().await, Some(Unread::Busy));
        app.close().await.unwrap();
        assert_eq!(read().await, Some(Unread::Gone));
    }
}
