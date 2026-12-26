//! Date, time and time zone via systemd-timedated
//! (`org.freedesktop.timedate1`, what `timedatectl` talks to).
//!
//! The setters ask polkit, which may ask the user for a password, so they use
//! the patient connection. timedated ends by itself when idle and does not
//! announce `NTPSynchronized`: read [`state`] while it is shown instead of
//! following the service, which would start it over and over.

use std::time::Duration;

use zbus::proxy::MethodFlags;
use zbus::zvariant::{DynamicType, OwnedObjectPath};
use zbus::{Connection, Proxy};

use super::{patient_system_bus, proxy, static_path, system_bus};

const TIMEDATE: &str = "org.freedesktop.timedate1";
const TIMEDATE_PATH: &str = "/org/freedesktop/timedate1";
const SYSTEMD: &str = "org.freedesktop.systemd1";
const SYSTEMD_PATH: &str = "/org/freedesktop/systemd1";
const SYSTEMD_MANAGER: &str = "org.freedesktop.systemd1.Manager";

/// Network time services, chrony (Fedora's) first.
const TIME_SERVICES: [&str; 4] = [
    "chronyd.service",
    "systemd-timesyncd.service",
    "ntpd.service",
    "ntpsec.service",
];
/// How long a time server may take to answer after a restart.
const SYNC_CHECKS: u32 = 30;
const SYNC_CHECK: Duration = Duration::from_secs(1);

/// [`sync_now`] found no time server. Shown by the caller in its language.
pub const NO_ANSWER: &str = "no time server answered";
/// polkit refused, or its prompt was closed.
pub const NOT_ALLOWED: &str = "administrator permission was not given";
/// The clock is set by hand while network time is on.
pub const NTP_IS_ON: &str = "turn off automatic time first";
/// No service that sets the clock from the network is installed.
pub const NO_NTP: &str = "no network time service is installed";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TimeDate {
    /// IANA name (`Europe/Istanbul`).
    pub timezone: String,
    /// The hardware clock runs in local time, as Windows expects it.
    pub local_rtc: bool,
    /// A network time service is installed.
    pub can_ntp: bool,
    pub ntp: bool,
    /// The kernel's clock has been set from the network.
    pub synchronized: bool,
}

/// The current settings.
pub async fn state() -> Result<TimeDate, String> {
    let conn = system_bus().await.map_err(readable)?;
    state_on(conn).await.map_err(readable)
}

/// Every time zone the system knows.
pub async fn timezones() -> Result<Vec<String>, String> {
    let list = async {
        let conn = system_bus().await?;
        timedate(conn).await?.call("ListTimezones", &()).await
    };
    list.await.map_err(readable)
}

pub async fn set_timezone(name: &str) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(readable)?;
    set(conn, "SetTimezone", &(name, true)).await
}

pub async fn set_ntp(on: bool) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(readable)?;
    set(conn, "SetNTP", &(on, true)).await
}

/// Keep the hardware clock in local time or in UTC. It is rewritten from the
/// system clock, which stays as it is.
pub async fn set_local_rtc(local: bool) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(readable)?;
    set(conn, "SetLocalRTC", &(local, false, true)).await
}

/// Set the clock, in microseconds since 1970. Refused while network time is
/// on.
pub async fn set_time(usec: i64) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(readable)?;
    set(conn, "SetTime", &(usec, false, true)).await
}

/// Set the clock from the network now, and wait until that has happened.
///
/// timedated has no call for it. A network time service corrects a clock that
/// is far off only right after its start (chrony's `makestep`), so it is
/// restarted, or switched on if it is off.
pub async fn sync_now() -> Result<(), String> {
    sync_on(patient_system_bus().await.map_err(readable)?).await
}

async fn sync_on(conn: &Connection) -> Result<(), String> {
    let ntp = state_on(conn).await.map_err(readable)?;
    match running_time_service(conn).await.filter(|_| ntp.ntp) {
        Some(unit) => restart(conn, unit).await.map_err(readable)?,
        None => set(conn, "SetNTP", &(true, true)).await?,
    }
    for _ in 0..SYNC_CHECKS {
        tokio::time::sleep(SYNC_CHECK).await;
        if state_on(conn).await.map_err(readable)?.synchronized {
            return Ok(());
        }
    }
    Err(NO_ANSWER.into())
}

async fn timedate(conn: &Connection) -> zbus::Result<Proxy<'static>> {
    proxy(conn, TIMEDATE, static_path(TIMEDATE_PATH), TIMEDATE).await
}

async fn state_on(conn: &Connection) -> zbus::Result<TimeDate> {
    let service = timedate(conn).await?;
    let flag = async |name: &str| service.get_property::<bool>(name).await;
    Ok(TimeDate {
        timezone: service.get_property("Timezone").await?,
        local_rtc: flag("LocalRTC").await?,
        can_ntp: flag("CanNTP").await?,
        ntp: flag("NTP").await?,
        synchronized: flag("NTPSynchronized").await?,
    })
}

/// The last argument of timedated's setters lets polkit ask the user.
async fn set<B>(conn: &Connection, method: &str, body: &B) -> Result<(), String>
where
    B: serde::Serialize + DynamicType,
{
    let call = async { timedate(conn).await?.call(method, body).await };
    call.await.map_err(readable)
}

async fn systemd(conn: &Connection) -> zbus::Result<Proxy<'static>> {
    proxy(conn, SYSTEMD, static_path(SYSTEMD_PATH), SYSTEMD_MANAGER).await
}

async fn running_time_service(conn: &Connection) -> Option<&'static str> {
    let manager = systemd(conn).await.ok()?;
    for unit in TIME_SERVICES {
        let Ok(path) = manager
            .call::<_, _, OwnedObjectPath>("GetUnit", &(unit,))
            .await
        else {
            continue;
        };
        let state = async {
            proxy(
                conn,
                SYSTEMD,
                path.into_inner(),
                "org.freedesktop.systemd1.Unit",
            )
            .await?
            .get_property::<String>("ActiveState")
            .await
        };
        if state.await.is_ok_and(|s| s == "active") {
            return Some(unit);
        }
    }
    None
}

async fn restart(conn: &Connection, unit: &str) -> zbus::Result<()> {
    systemd(conn)
        .await?
        .call_with_flags::<_, _, OwnedObjectPath>(
            "RestartUnit",
            MethodFlags::AllowInteractiveAuth.into(),
            &(unit, "replace"),
        )
        .await
        .map(|_| ())
}

/// What went wrong, in words where it is known.
fn readable(err: impl Into<zbus::Error>) -> String {
    let err = err.into();
    let name = match &err {
        zbus::Error::MethodError(name, ..) => name.as_str().to_owned(),
        zbus::Error::FDO(fdo) => {
            use zbus::DBusError as _;
            fdo.name().as_str().to_owned()
        }
        _ => String::new(),
    };
    match name.as_str() {
        "org.freedesktop.DBus.Error.AccessDenied"
        | "org.freedesktop.DBus.Error.AuthFailed"
        | "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired" => NOT_ALLOWED.into(),
        "org.freedesktop.timedate1.AutomaticTimeSyncEnabled" => NTP_IS_ON.into(),
        "org.freedesktop.timedate1.NoNTPSupport" => NO_NTP.into(),
        _ => match err {
            zbus::Error::MethodError(_, Some(text), _) => text,
            err => err.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use zbus::fdo;
    use zbus::zvariant::ObjectPath;

    use super::*;

    /// What the stand-ins were asked for.
    type Calls = Arc<Mutex<Vec<String>>>;

    struct Timedated {
        calls: Calls,
        ntp: bool,
    }

    #[zbus::interface(name = "org.freedesktop.timedate1")]
    impl Timedated {
        #[zbus(property)]
        fn timezone(&self) -> &str {
            "America/New_York"
        }
        #[zbus(property, name = "LocalRTC")]
        fn local_rtc(&self) -> bool {
            true
        }
        #[zbus(property, name = "CanNTP")]
        fn can_ntp(&self) -> bool {
            true
        }
        #[zbus(property, name = "NTP")]
        fn ntp(&self) -> bool {
            self.ntp
        }
        #[zbus(property, name = "NTPSynchronized")]
        fn ntp_synchronized(&self) -> bool {
            true
        }

        fn set_timezone(&self, name: &str, interactive: bool) -> fdo::Result<()> {
            self.log(format!("zone {name} {interactive}"));
            match name {
                "Europe/Istanbul" => Ok(()),
                _ => Err(fdo::Error::AccessDenied("Permission denied".into())),
            }
        }
        #[zbus(name = "SetLocalRTC")]
        fn set_local_rtc(&self, local: bool, fix_system: bool, interactive: bool) {
            self.log(format!("rtc {local} {fix_system} {interactive}"));
        }
    }

    impl Timedated {
        fn log(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
    }

    struct Manager(Calls);

    #[zbus::interface(name = "org.freedesktop.systemd1.Manager")]
    impl Manager {
        fn get_unit(&self, name: &str) -> fdo::Result<ObjectPath<'static>> {
            match name {
                "chronyd.service" => Ok(ObjectPath::from_static_str_unchecked("/unit")),
                _ => Err(fdo::Error::Failed("not loaded".into())),
            }
        }
        fn restart_unit(
            &self,
            #[zbus(header)] header: zbus::message::Header<'_>,
            name: &str,
            mode: &str,
        ) -> ObjectPath<'static> {
            use zbus::message::Flags;
            let asks = header
                .primary()
                .flags()
                .contains(Flags::AllowInteractiveAuth);
            let call = format!("restart {name} {mode} {asks}");
            self.0.lock().unwrap().push(call);
            ObjectPath::from_static_str_unchecked("/job")
        }
    }

    struct Unit;

    #[zbus::interface(name = "org.freedesktop.systemd1.Unit")]
    impl Unit {
        #[zbus(property)]
        fn active_state(&self) -> &str {
            "active"
        }
    }

    async fn stand_ins() -> (Connection, Connection, Calls) {
        let calls = Calls::default();
        let (ours, theirs) = tokio::net::UnixStream::pair().unwrap();
        let timedated = Timedated {
            calls: calls.clone(),
            ntp: true,
        };
        let service = zbus::connection::Builder::unix_stream(theirs)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(TIMEDATE_PATH, timedated)
            .unwrap()
            .serve_at(SYSTEMD_PATH, Manager(calls.clone()))
            .unwrap()
            .serve_at("/unit", Unit)
            .unwrap();
        let client = zbus::connection::Builder::unix_stream(ours).p2p();
        let (service, client) = tokio::try_join!(service.build(), client.build()).unwrap();
        (service, client, calls)
    }

    #[tokio::test]
    async fn settings_are_read_and_changed() {
        let (_service, conn, calls) = stand_ins().await;
        let state = state_on(&conn).await.unwrap();
        assert_eq!(state.timezone, "America/New_York");
        assert!(state.local_rtc && state.can_ntp && state.ntp && state.synchronized);

        let zone = set(&conn, "SetTimezone", &("Europe/Istanbul", true)).await;
        assert_eq!(zone, Ok(()));
        let refused = set(&conn, "SetTimezone", &("Mars/Base", true)).await;
        assert_eq!(refused, Err(NOT_ALLOWED.into()), "polkit said no");
        let rtc = set(&conn, "SetLocalRTC", &(false, false, true)).await;
        assert_eq!(rtc, Ok(()));
        let calls = calls.lock().unwrap();
        assert_eq!(
            calls[..],
            [
                "zone Europe/Istanbul true",
                "zone Mars/Base true",
                "rtc false false true"
            ]
        );
    }

    #[tokio::test]
    async fn a_sync_restarts_the_running_time_service() {
        let (_service, conn, calls) = stand_ins().await;
        assert_eq!(sync_on(&conn).await, Ok(()));
        assert_eq!(
            calls.lock().unwrap()[..],
            ["restart chronyd.service replace true"]
        );
    }
}
