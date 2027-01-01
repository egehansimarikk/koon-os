//! NetworkManager (`org.freedesktop.NetworkManager`): connection status for
//! the panel, plus the Wi-Fi radio switch, access-point list, connecting and
//! forgetting networks, and the addresses of each adapter, used by Quick
//! Settings and Kōon Settings. Privileged calls are authorised by polkit.

use std::collections::HashMap;
use std::time::Duration;

use futures::Stream;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{patient_system_bus, property, proxy, set_property, static_path, system_bus, watch};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const NM_CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const NM_IP4: &str = "org.freedesktop.NetworkManager.IP4Config";
/// `NM_DEVICE_STATE_ACTIVATED`
const DEVICE_ACTIVATED: u32 = 100;
/// `NM_ACTIVE_CONNECTION_STATE_ACTIVATED` / `_DEACTIVATING`
const ACTIVE_ACTIVATED: u32 = 2;
const ACTIVE_DEACTIVATING: u32 = 3;
/// How long a connection attempt may take (NetworkManager itself waits 25 s
/// for a password check and 45 s for DHCP).
const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
/// `NM_DEVICE_TYPE_ETHERNET`
const DEVICE_TYPE_ETHERNET: u32 = 1;
/// `NM_DEVICE_TYPE_WIFI`
const DEVICE_TYPE_WIFI: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkStatus {
    Wifi {
        ssid: String,
        strength: u8,
    },
    Wired {
        name: String,
    },
    /// VPN, modem, bridge… anything that is neither Wi-Fi nor Ethernet.
    Other {
        name: String,
    },
    Disconnected,
    /// NetworkManager is not running / not reachable.
    Unknown,
}

impl NetworkStatus {
    /// Short label for the panel.
    pub fn label(&self) -> String {
        match self {
            NetworkStatus::Wifi { ssid, .. } => ssid.clone(),
            NetworkStatus::Wired { name } | NetworkStatus::Other { name } => name.clone(),
            NetworkStatus::Disconnected => "Offline".into(),
            NetworkStatus::Unknown => "Network".into(),
        }
    }

    /// Looks the same in a panel: the signal strength moves by a few percent
    /// all the time and only counts in steps of [`signal_level`].
    fn looks_like(&self, other: &Self) -> bool {
        match (self, other) {
            (
                NetworkStatus::Wifi { ssid, strength },
                NetworkStatus::Wifi {
                    ssid: ssid2,
                    strength: strength2,
                },
            ) => ssid == ssid2 && signal_level(*strength) == signal_level(*strength2),
            (a, b) => a == b,
        }
    }
}

/// Bars to show for a signal strength in percent: 1 (weak) to 3 (good).
pub fn signal_level(strength: u8) -> u8 {
    match strength {
        0..=33 => 1,
        34..=60 => 2,
        _ => 3,
    }
}

/// Query the primary connection.
pub async fn status() -> NetworkStatus {
    match query().await {
        Ok(s) => s,
        Err(err) => {
            log::debug!("NetworkManager unavailable: {err}");
            NetworkStatus::Unknown
        }
    }
}

/// The primary connection now and whenever it changes. The strength of a
/// Wi-Fi connection is only refreshed in steps of [`signal_level`].
pub fn stream() -> impl Stream<Item = NetworkStatus> {
    watch(
        NM,
        NM_PATH,
        // NetworkManager steps through several states per (dis)connect.
        Duration::from_millis(300),
        status,
        NetworkStatus::looks_like,
    )
}

async fn query() -> zbus::Result<NetworkStatus> {
    let primary: OwnedObjectPath =
        property(NM, static_path(NM_PATH), NM, "PrimaryConnection").await?;
    if primary.as_str() == "/" {
        return Ok(NetworkStatus::Disconnected);
    }
    let kind: String = property(NM, primary.clone().into_inner(), NM_ACTIVE, "Type").await?;
    let name: String = property(NM, primary.clone().into_inner(), NM_ACTIVE, "Id").await?;
    Ok(match kind.as_str() {
        "802-11-wireless" => {
            let ap: OwnedObjectPath =
                property(NM, primary.into_inner(), NM_ACTIVE, "SpecificObject").await?;
            let strength = if ap.as_str() == "/" {
                0
            } else {
                property::<u8>(NM, ap.into_inner(), NM_AP, "Strength")
                    .await
                    .unwrap_or(0)
            };
            NetworkStatus::Wifi {
                ssid: name,
                strength,
            }
        }
        "802-3-ethernet" => NetworkStatus::Wired { name },
        _ => NetworkStatus::Other { name },
    })
}

// ---------------------------------------------------------------------------
// Wi-Fi
// ---------------------------------------------------------------------------

/// A visible Wi-Fi network (strongest access point per SSID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessPoint {
    pub ssid: String,
    pub strength: u8,
    /// WEP/WPA/WPA2/WPA3 protected.
    pub secured: bool,
    /// WPA3 without a WPA2 transition mode.
    pub sae_only: bool,
    /// Currently connected.
    pub active: bool,
    /// A saved connection profile can be used here (no password needed).
    pub known: bool,
    /// There are saved profiles, which [`forget`] deletes. They may be of no
    /// use here: bound to another adapter or to the adapter's former name,
    /// or made for another kind of security.
    pub saved: bool,
    /// NetworkManager object path of the access point.
    pub path: String,
    /// Object path of the wireless device that sees it.
    pub device: String,
}

/// Is the Wi-Fi radio enabled? `None` without NetworkManager.
pub async fn wifi_enabled() -> Option<bool> {
    property(NM, static_path(NM_PATH), NM, "WirelessEnabled")
        .await
        .ok()
}

/// Is there any Wi-Fi hardware at all?
pub async fn has_wifi_device() -> bool {
    !wifi_devices().await.is_empty()
}

/// Turn the Wi-Fi radio on or off.
pub async fn set_wifi_enabled(enabled: bool) -> Result<(), String> {
    set_property(NM, static_path(NM_PATH), NM, "WirelessEnabled", enabled).await
}

async fn devices() -> Vec<OwnedObjectPath> {
    let Ok(conn) = system_bus().await else {
        return Vec::new();
    };
    let Ok(nm) = proxy(conn, NM, static_path(NM_PATH), NM).await else {
        return Vec::new();
    };
    nm.call("GetDevices", &()).await.unwrap_or_default()
}

/// A wired or Wi-Fi adapter and its IPv4 configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Link {
    /// Kernel name, e.g. `enp3s0`.
    pub interface: String,
    pub wifi: bool,
    pub connected: bool,
    /// `192.168.1.5/24`, …
    pub addresses: Vec<String>,
    pub gateway: String,
    pub dns: Vec<String>,
    pub mac: String,
}

/// Wired and Wi-Fi adapters with their addresses, connected ones first.
pub async fn links() -> Vec<Link> {
    let mut out = Vec::new();
    for dev in devices().await {
        if let Ok(Some(link)) = link(dev).await {
            out.push(link);
        }
    }
    out.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(a.wifi.cmp(&b.wifi))
            .then_with(|| a.interface.cmp(&b.interface))
    });
    out
}

async fn link(dev: OwnedObjectPath) -> zbus::Result<Option<Link>> {
    let conn = system_bus().await?;
    let p = proxy(conn, NM, dev.as_ref(), NM_DEVICE).await?;
    let kind: u32 = p.get_property("DeviceType").await?;
    if !matches!(kind, DEVICE_TYPE_ETHERNET | DEVICE_TYPE_WIFI) {
        return Ok(None);
    }
    let state: u32 = p.get_property("State").await?;
    let mut link = Link {
        interface: p.get_property("Interface").await?,
        wifi: kind == DEVICE_TYPE_WIFI,
        connected: state == DEVICE_ACTIVATED,
        mac: p.get_property("HwAddress").await.unwrap_or_default(),
        ..Link::default()
    };
    let ip: OwnedObjectPath = p.get_property("Ip4Config").await?;
    if link.connected && ip.as_str() != "/" {
        let ip = proxy(conn, NM, ip.as_ref(), NM_IP4).await?;
        type Rows = Vec<HashMap<String, OwnedValue>>;
        let rows: Rows = ip.get_property("AddressData").await.unwrap_or_default();
        link.addresses = rows.iter().filter_map(address).collect();
        link.gateway = ip.get_property("Gateway").await.unwrap_or_default();
        let rows: Rows = ip.get_property("NameserverData").await.unwrap_or_default();
        link.dns = rows.iter().filter_map(address).collect();
    }
    Ok(Some(link))
}

/// `address` (and `/prefix`, if any) of an `AddressData` row.
fn address(row: &HashMap<String, OwnedValue>) -> Option<String> {
    let Value::Str(address) = &**row.get("address")? else {
        return None;
    };
    Some(match row.get("prefix").map(|v| &**v) {
        Some(Value::U32(prefix)) => format!("{address}/{prefix}"),
        _ => address.to_string(),
    })
}

async fn wifi_devices() -> Vec<OwnedObjectPath> {
    let mut wifi = Vec::new();
    for dev in devices().await {
        let kind: u32 = property(NM, dev.as_ref(), NM_DEVICE, "DeviceType")
            .await
            .unwrap_or(0);
        if kind == DEVICE_TYPE_WIFI {
            wifi.push(dev);
        }
    }
    wifi
}

/// Ask every wireless device to rescan (results arrive a few seconds later).
pub async fn request_scan() {
    let Ok(conn) = system_bus().await else {
        return;
    };
    for dev in wifi_devices().await {
        if let Ok(p) = proxy(conn, NM, dev.as_ref(), NM_WIRELESS).await {
            let options: HashMap<&str, Value<'_>> = HashMap::new();
            if let Err(err) = p.call_method("RequestScan", &(options,)).await {
                log::debug!("Wi-Fi scan request failed: {err}");
            }
        }
    }
}

/// Leaves the wireless network. It is not joined again by itself until it is
/// chosen.
pub async fn disconnect() -> Result<(), String> {
    let conn = system_bus().await.map_err(readable)?;
    for dev in wifi_devices().await {
        let device = proxy(conn, NM, dev.as_ref(), NM_DEVICE)
            .await
            .map_err(readable)?;
        // One that is not connected says so with an error.
        if let Err(err) = device.call_method("Disconnect", &()).await {
            log::debug!("cannot disconnect {dev}: {err}");
        }
    }
    Ok(())
}

/// Visible networks, connected first, then by signal strength.
pub async fn access_points() -> Vec<AccessPoint> {
    let mut by_ssid: HashMap<String, AccessPoint> = HashMap::new();
    let Ok(conn) = system_bus().await else {
        return Vec::new();
    };
    let profiles = saved_wifi_profiles(conn).await;
    for dev in wifi_devices().await {
        let Ok(p) = proxy(conn, NM, dev.as_ref(), NM_WIRELESS).await else {
            continue;
        };
        let available = available_profiles(conn, dev.as_ref()).await;
        let active: OwnedObjectPath = p
            .get_property("ActiveAccessPoint")
            .await
            .unwrap_or_else(|_| OwnedObjectPath::from(static_path("/")));
        let aps: Vec<OwnedObjectPath> = p.call("GetAllAccessPoints", &()).await.unwrap_or_default();
        for ap in aps {
            let Some(mut info) = access_point(ap.as_ref(), dev.as_str()).await else {
                continue;
            };
            info.active = ap == active;
            info.saved = profiles.iter().any(|p| p.ssid == info.ssid);
            info.known = !usable(&profiles, &info.ssid, available.as_deref()).is_empty();
            match by_ssid.get(&info.ssid) {
                Some(prev) if prev.active || (prev.strength >= info.strength && !info.active) => {}
                _ => {
                    by_ssid.insert(info.ssid.clone(), info);
                }
            }
        }
    }
    let mut list: Vec<AccessPoint> = by_ssid.into_values().collect();
    sort_access_points(&mut list);
    list
}

fn sort_access_points(list: &mut [AccessPoint]) {
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then(b.strength.cmp(&a.strength))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
}

async fn access_point(path: ObjectPath<'_>, device: &str) -> Option<AccessPoint> {
    let conn = system_bus().await.ok()?;
    let p = proxy(conn, NM, path.clone(), NM_AP).await.ok()?;
    let ssid: Vec<u8> = p.get_property("Ssid").await.ok()?;
    let ssid = String::from_utf8_lossy(&ssid).trim().to_string();
    if ssid.is_empty() {
        return None; // hidden network
    }
    let strength: u8 = p.get_property("Strength").await.unwrap_or(0);
    let flags: u32 = p.get_property("Flags").await.unwrap_or(0);
    let wpa: u32 = p.get_property("WpaFlags").await.unwrap_or(0);
    let rsn: u32 = p.get_property("RsnFlags").await.unwrap_or(0);
    Some(AccessPoint {
        ssid,
        strength,
        // NM_802_11_AP_FLAGS_PRIVACY = 0x1
        secured: flags & 0x1 != 0 || wpa != 0 || rsn != 0,
        // NM_802_11_AP_SEC_KEY_MGMT_PSK = 0x100, _SAE = 0x400
        sae_only: rsn & 0x400 != 0 && (rsn | wpa) & 0x100 == 0,
        active: false,
        known: false,
        saved: false,
        path: path.to_string(),
        device: device.to_string(),
    })
}

type ConnectionSettings = HashMap<String, HashMap<String, OwnedValue>>;

/// A saved Wi-Fi profile. An SSID may have several.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Profile {
    ssid: String,
    path: OwnedObjectPath,
    /// When it last connected (Unix time), 0 for never.
    last_used: u64,
}

async fn saved_wifi_profiles(conn: &zbus::Connection) -> Vec<Profile> {
    let mut out = Vec::new();
    let Ok(settings) = proxy(conn, NM, static_path(NM_SETTINGS_PATH), NM_SETTINGS).await else {
        return out;
    };
    let profiles: Vec<OwnedObjectPath> = settings
        .call("ListConnections", &())
        .await
        .unwrap_or_default();
    for path in profiles {
        let Ok(p) = proxy(conn, NM, path.as_ref(), NM_CONNECTION).await else {
            continue;
        };
        let Ok(cfg) = p.call::<_, _, ConnectionSettings>("GetSettings", &()).await else {
            continue;
        };
        if let Some(ssid) = wifi_ssid_of(&cfg) {
            let last_used = match cfg["connection"].get("timestamp").map(|v| &**v) {
                Some(Value::U64(time)) => *time,
                _ => 0,
            };
            out.push(Profile {
                ssid,
                path,
                last_used,
            });
        }
    }
    out
}

/// The profiles that NetworkManager would activate on `device` right now. It
/// checks the interface name, the MAC address and the security of the access
/// points in range. `None` if it doesn't say.
async fn available_profiles(
    conn: &zbus::Connection,
    device: ObjectPath<'_>,
) -> Option<Vec<OwnedObjectPath>> {
    proxy(conn, NM, device, NM_DEVICE)
        .await
        .ok()?
        .get_property("AvailableConnections")
        .await
        .ok()
}

/// The profiles of `ssid` worth trying on a device with these `available`
/// ones, the last used first.
fn usable<'a>(
    profiles: &'a [Profile],
    ssid: &str,
    available: Option<&[OwnedObjectPath]>,
) -> Vec<&'a Profile> {
    let mut out: Vec<&Profile> = profiles
        .iter()
        .filter(|p| p.ssid == ssid && available.is_none_or(|a| a.contains(&p.path)))
        .collect();
    out.sort_by_key(|p| std::cmp::Reverse(p.last_used));
    out
}

/// Forget a network: delete every saved profile of `ssid` (this disconnects
/// it too).
pub async fn forget(ssid: &str) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(readable)?;
    for profile in saved_wifi_profiles(conn).await {
        if profile.ssid == ssid {
            delete_profile(conn, &profile.path)
                .await
                .map_err(readable)?;
        }
    }
    Ok(())
}

async fn delete_profile(conn: &zbus::Connection, profile: &OwnedObjectPath) -> zbus::Result<()> {
    proxy(conn, NM, profile.as_ref(), NM_CONNECTION)
        .await?
        .call_method("Delete", &())
        .await
        .map(|_| ())
}

/// Wait until an activation succeeds or fails.
async fn wait_active(conn: &zbus::Connection, active: &OwnedObjectPath) -> Result<(), String> {
    let p = proxy(conn, NM, active.as_ref(), NM_ACTIVE)
        .await
        .map_err(readable)?;
    let attempt = async {
        loop {
            // NetworkManager removes the object of a failed attempt.
            match p.get_property::<u32>("State").await {
                Ok(ACTIVE_ACTIVATED) => return Ok(()),
                Ok(state) if state < ACTIVE_DEACTIVATING => {}
                _ => return Err("could not connect (wrong password?)".to_string()),
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
    };
    tokio::time::timeout(CONNECT_TIMEOUT, attempt)
        .await
        .unwrap_or_else(|_| Err("the connection timed out".into()))
}

/// The SSID of a Wi-Fi connection profile, if it is one.
fn wifi_ssid_of(cfg: &ConnectionSettings) -> Option<String> {
    let kind = cfg.get("connection")?.get("type")?;
    if !matches!(&**kind, Value::Str(s) if s.as_str() == "802-11-wireless") {
        return None;
    }
    match &**cfg.get("802-11-wireless")?.get("ssid")? {
        Value::Array(bytes) => {
            let raw: Vec<u8> = bytes
                .iter()
                .filter_map(|b| match b {
                    Value::U8(b) => Some(*b),
                    _ => None,
                })
                .collect();
            Some(String::from_utf8_lossy(&raw).trim().to_string())
        }
        _ => None,
    }
}

/// The part of a D-Bus error that is written for people.
fn readable(err: zbus::Error) -> String {
    match err {
        zbus::Error::MethodError(_, Some(detail), _) if !detail.is_empty() => detail,
        err => err.to_string(),
    }
}

/// Connect to `ap` and wait for the result. Without a `password`, the saved
/// profiles that fit the device are tried, the last used first; saved ones
/// that don't fit are left alone. New networks, and known ones whose
/// profiles are of no use, get a new profile: secured ones need `password`
/// for it (WPA-PSK, or SAE on WPA3-only networks). A new profile that fails
/// to connect is deleted.
pub async fn connect(ap: &AccessPoint, password: Option<&str>) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(readable)?;
    connect_on(conn, ap, password.filter(|p| !p.is_empty())).await
}

async fn connect_on(
    conn: &zbus::Connection,
    ap: &AccessPoint,
    password: Option<&str>,
) -> Result<(), String> {
    let nm = proxy(conn, NM, static_path(NM_PATH), NM)
        .await
        .map_err(readable)?;
    let device = ObjectPath::try_from(ap.device.as_str()).map_err(|e| e.to_string())?;
    let specific = ObjectPath::try_from(ap.path.as_str()).map_err(|e| e.to_string())?;

    // A password is only typed when the saved profiles didn't do.
    if password.is_none() {
        let profiles = saved_wifi_profiles(conn).await;
        let available = available_profiles(conn, device.as_ref()).await;
        let mut failure = None;
        for profile in usable(&profiles, &ap.ssid, available.as_deref()) {
            let result = match nm
                .call("ActivateConnection", &(&profile.path, &device, &specific))
                .await
            {
                Ok(active) => wait_active(conn, &active).await,
                Err(err) => Err(readable(err)),
            };
            let Err(err) = result else {
                return Ok(());
            };
            log::info!("saved profile {} failed: {err}", profile.path);
            // The one used last says most about what is wrong.
            failure.get_or_insert(err);
        }
        if let Some(err) = failure {
            return Err(err);
        }
    }

    let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
    if ap.secured {
        let psk = password.ok_or_else(|| "a password is required".to_string())?;
        let mut security: HashMap<&str, Value<'_>> = HashMap::new();
        let key_mgmt = if ap.sae_only { "sae" } else { "wpa-psk" };
        security.insert("key-mgmt", Value::from(key_mgmt));
        security.insert("psk", Value::from(psk));
        settings.insert("802-11-wireless-security", security);
    }
    let (profile, active): (OwnedObjectPath, OwnedObjectPath) = nm
        .call("AddAndActivateConnection", &(settings, device, specific))
        .await
        .map_err(readable)?;
    let result = wait_active(conn, &active).await;
    if result.is_err()
        && let Err(err) = delete_profile(conn, &profile).await
    {
        log::debug!("cannot delete the failed profile: {err}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ap(ssid: &str, strength: u8, active: bool) -> AccessPoint {
        AccessPoint {
            ssid: ssid.into(),
            strength,
            secured: true,
            sae_only: false,
            active,
            known: false,
            saved: false,
            path: "/".into(),
            device: "/".into(),
        }
    }

    #[test]
    fn active_network_sorts_first() {
        let mut list = vec![ap("b", 90, false), ap("a", 40, true), ap("c", 70, false)];
        sort_access_points(&mut list);
        let order: Vec<&str> = list.iter().map(|a| a.ssid.as_str()).collect();
        assert_eq!(order, ["a", "b", "c"]);
    }

    #[test]
    fn formats_addresses() {
        let value = |v: Value<'static>| OwnedValue::try_from(v).unwrap();
        let mut row = HashMap::from([("address".to_string(), value("10.0.0.2".into()))]);
        assert_eq!(address(&row).as_deref(), Some("10.0.0.2"));
        row.insert("prefix".into(), value(24_u32.into()));
        assert_eq!(address(&row).as_deref(), Some("10.0.0.2/24"));
        assert_eq!(address(&HashMap::new()), None);
    }

    #[test]
    fn reads_ssid_from_profile() {
        let mut connection = HashMap::new();
        connection.insert(
            "type".to_string(),
            OwnedValue::try_from(Value::from("802-11-wireless")).unwrap(),
        );
        let mut wifi = HashMap::new();
        wifi.insert(
            "ssid".to_string(),
            OwnedValue::try_from(Value::from(b"Home".to_vec())).unwrap(),
        );
        let mut cfg: ConnectionSettings = HashMap::new();
        cfg.insert("connection".into(), connection);
        cfg.insert("802-11-wireless".into(), wifi);
        assert_eq!(wifi_ssid_of(&cfg), Some("Home".into()));
    }

    const DEV: &str = "/dev/1";
    const HOME: &str = "/ap/1";

    /// NetworkManager with one device, and what it was asked to do.
    #[derive(Default)]
    struct Fake {
        /// Profiles: path, SSID, last used, and whether they fit the device.
        profiles: Vec<(&'static str, &'static str, u64, bool)>,
        /// Paths whose activation fails later, as with a wrong password.
        broken: Vec<&'static str>,
        log: std::sync::Mutex<Vec<String>>,
    }
    type Shared = std::sync::Arc<Fake>;

    impl Fake {
        fn note(&self, what: String) {
            self.log.lock().unwrap().push(what);
        }
    }

    fn path(path: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(path).unwrap()
    }

    struct Manager(Shared);
    #[zbus::interface(name = "org.freedesktop.NetworkManager")]
    impl Manager {
        fn activate_connection(
            &self,
            profile: OwnedObjectPath,
            device: OwnedObjectPath,
            ap: OwnedObjectPath,
        ) -> zbus::fdo::Result<OwnedObjectPath> {
            assert_eq!((device.as_str(), ap.as_str()), (DEV, HOME));
            self.0.note(format!("activate {profile}"));
            let fits = self
                .0
                .profiles
                .iter()
                .any(|p| p.0 == profile.as_str() && p.3);
            if !fits {
                return Err(zbus::fdo::Error::Failed("not available on device".into()));
            }
            let broken = self.0.broken.contains(&profile.as_str());
            Ok(path(if broken {
                "/active/failed"
            } else {
                "/active/ok"
            }))
        }

        fn add_and_activate_connection(
            &self,
            settings: ConnectionSettings,
            _device: OwnedObjectPath,
            _ap: OwnedObjectPath,
        ) -> (OwnedObjectPath, OwnedObjectPath) {
            let security = settings.get("802-11-wireless-security");
            let psk = security.map(|s| String::try_from(s["psk"].clone()).unwrap());
            self.0
                .note(format!("add {}", psk.as_deref().unwrap_or("open")));
            let wrong = psk.as_deref() == Some("wrong-password");
            let active = if wrong {
                "/active/failed"
            } else {
                "/active/ok"
            };
            (path("/new"), path(active))
        }
    }

    struct Settings(Shared);
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings")]
    impl Settings {
        fn list_connections(&self) -> Vec<OwnedObjectPath> {
            self.0.profiles.iter().map(|p| path(p.0)).collect()
        }
    }

    struct Saved(Shared, &'static str);
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
    impl Saved {
        fn get_settings(&self) -> ConnectionSettings {
            let profile = self.0.profiles.iter().find(|p| p.0 == self.1).unwrap();
            let value = |v: Value<'static>| OwnedValue::try_from(v).unwrap();
            let connection = HashMap::from([
                ("type".to_string(), value("802-11-wireless".into())),
                ("timestamp".to_string(), value(profile.2.into())),
            ]);
            let ssid = value(profile.1.as_bytes().to_vec().into());
            HashMap::from([
                ("connection".to_string(), connection),
                (
                    "802-11-wireless".to_string(),
                    HashMap::from([("ssid".to_string(), ssid)]),
                ),
            ])
        }

        fn delete(&self) {
            self.0.note(format!("delete {}", self.1));
        }
    }

    struct Device(Shared);
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
    impl Device {
        #[zbus(property)]
        fn available_connections(&self) -> Vec<OwnedObjectPath> {
            let fitting = self.0.profiles.iter().filter(|p| p.3);
            fitting.map(|p| path(p.0)).collect()
        }
    }

    struct Active(u32);
    #[zbus::interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
    impl Active {
        #[zbus(property)]
        fn state(&self) -> u32 {
            self.0
        }
    }

    /// Connect to "Home" and return the result and what was done for it.
    async fn try_connect(
        fake: Fake,
        secured: bool,
        password: Option<&str>,
    ) -> (Result<(), String>, Vec<String>) {
        let fake = Shared::new(fake);
        let (ours, theirs) = tokio::net::UnixStream::pair().unwrap();
        let mut service = zbus::connection::Builder::unix_stream(theirs)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(NM_PATH, Manager(fake.clone()))
            .unwrap()
            .serve_at(NM_SETTINGS_PATH, Settings(fake.clone()))
            .unwrap()
            .serve_at(DEV, Device(fake.clone()))
            .unwrap()
            .serve_at("/active/ok", Active(ACTIVE_ACTIVATED))
            .unwrap()
            .serve_at("/active/failed", Active(4))
            .unwrap()
            .serve_at("/new", Saved(fake.clone(), "/new"))
            .unwrap();
        for profile in &fake.profiles {
            service = service
                .serve_at(profile.0, Saved(fake.clone(), profile.0))
                .unwrap();
        }
        let client = zbus::connection::Builder::unix_stream(ours).p2p();
        let (_service, client) = tokio::try_join!(service.build(), client.build()).unwrap();
        let home = AccessPoint {
            secured,
            path: HOME.into(),
            device: DEV.into(),
            ..ap("Home", 80, false)
        };
        let result = connect_on(&client, &home, password).await;
        let log = fake.log.lock().unwrap().clone();
        (result, log)
    }

    /// The first saved profile used to be activated, whether it fitted the
    /// adapter or not.
    #[tokio::test]
    async fn a_profile_for_another_interface_is_passed_over() {
        let fake = Fake {
            profiles: vec![
                ("/stale", "Home", 90, false),
                ("/other", "Office", 80, true),
                ("/old", "Home", 10, true),
                ("/recent", "Home", 50, true),
            ],
            ..Fake::default()
        };
        let (result, log) = try_connect(fake, true, None).await;
        assert_eq!(result, Ok(()));
        assert_eq!(log, ["activate /recent"]);
    }

    #[tokio::test]
    async fn the_next_profile_is_tried_when_one_fails() {
        let fake = Fake {
            profiles: vec![("/a", "Home", 9, true), ("/b", "Home", 5, true)],
            broken: vec!["/a"],
            ..Fake::default()
        };
        let (result, log) = try_connect(fake, true, None).await;
        assert_eq!(result, Ok(()));
        assert_eq!(log, ["activate /a", "activate /b"]);
    }

    #[tokio::test]
    async fn without_a_fitting_profile_a_new_one_is_made() {
        let stale = || Fake {
            profiles: vec![("/stale", "Home", 90, false)],
            ..Fake::default()
        };
        let (result, log) = try_connect(stale(), true, None).await;
        assert_eq!(result, Err("a password is required".into()));
        assert!(log.is_empty(), "{log:?}");

        let (result, log) = try_connect(stale(), true, Some("right-password")).await;
        assert_eq!((result, log), (Ok(()), vec!["add right-password".into()]));

        let (result, log) = try_connect(stale(), false, None).await;
        assert_eq!((result, log), (Ok(()), vec!["add open".into()]));
    }

    /// Without this, a changed password could only be entered after
    /// forgetting the network.
    #[tokio::test]
    async fn a_typed_password_is_used_despite_a_saved_profile() {
        let fake = || Fake {
            profiles: vec![("/a", "Home", 9, true)],
            broken: vec!["/a"],
            ..Fake::default()
        };
        let (result, log) = try_connect(fake(), true, None).await;
        assert!(result.is_err());
        assert_eq!(log, ["activate /a"]);
        let (result, log) = try_connect(fake(), true, Some("right-password")).await;
        assert_eq!((result, log), (Ok(()), vec!["add right-password".into()]));
        // A failed new profile goes, the saved one stays.
        let (result, log) = try_connect(fake(), true, Some("wrong-password")).await;
        assert!(result.is_err());
        assert_eq!(log, ["add wrong-password", "delete /new"]);
    }
}
