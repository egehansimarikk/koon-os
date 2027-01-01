//! The login keyring of GNOME Keyring, which opens with the login password.

use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{proxy, session_bus, static_path};

const SECRETS: &str = "org.freedesktop.secrets";
const LOGIN: &str = "/org/freedesktop/secrets/collection/login";

/// Opens the login keyring if it is locked, as after a login without a
/// password. `Ok(false)` if there was nothing to do.
pub async fn unlock(password: &[u8]) -> zbus::Result<bool> {
    let bus = session_bus().await?;
    let properties = "org.freedesktop.DBus.Properties";
    let keyring = proxy(bus, SECRETS, static_path(LOGIN), properties).await?;
    let asked = ("org.freedesktop.Secret.Collection", "Locked");
    let locked: OwnedValue = keyring.call("Get", &asked).await?;
    if !bool::try_from(locked)? {
        return Ok(false);
    }
    let path = || static_path("/org/freedesktop/secrets");
    let service = proxy(bus, SECRETS, path(), "org.freedesktop.Secret.Service").await?;
    // Plain: it goes from process to process of one user.
    let (_, session): (OwnedValue, OwnedObjectPath) = service
        .call("OpenSession", &("plain", Value::from("")))
        .await?;
    // What `gnome-keyring-daemon` itself offers to whoever changes or knows
    // the login password; other services have no such thing.
    let inner = "org.gnome.keyring.InternalUnsupportedGuiltRiddenInterface";
    let daemon = proxy(bus, SECRETS, path(), inner).await?;
    let secret: (ObjectPath<'_>, &[u8], &[u8], &str) =
        (session.as_ref(), &[], password, "text/plain");
    let () = daemon
        .call("UnlockWithMasterPassword", &(static_path(LOGIN), secret))
        .await?;
    Ok(true)
}
