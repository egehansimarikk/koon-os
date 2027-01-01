//! Whether someone can show who they are with a finger (`fprintd`).

use zbus::zvariant::OwnedObjectPath;

use super::{proxy, static_path, system_bus};

const FPRINT: &str = "net.reactivated.Fprint";

/// There is a reader, and it knows a finger of `user`.
pub async fn is_enrolled(user: &str) -> bool {
    let fingers = async {
        let bus = system_bus().await?;
        let path = static_path("/net/reactivated/Fprint/Manager");
        let manager = proxy(bus, FPRINT, path, "net.reactivated.Fprint.Manager").await?;
        let device: OwnedObjectPath = manager.call("GetDefaultDevice", &()).await?;
        let device = proxy(
            bus,
            FPRINT,
            device.into_inner(),
            "net.reactivated.Fprint.Device",
        )
        .await?;
        let fingers: Vec<String> = device.call("ListEnrolledFingers", &(user,)).await?;
        zbus::Result::Ok(fingers)
    };
    match fingers.await {
        Ok(fingers) => !fingers.is_empty(),
        Err(err) => {
            log::debug!("no fingerprint reader to use: {err}");
            false
        }
    }
}
