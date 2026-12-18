//! mDNS: the board answers to `http://<crate name>.local` (e.g. `iotemplate.local`), so nobody
//! has to hunt for its IP address. Needs the `espressif/mdns` component (see Cargo.toml).

use anyhow::Result;
use esp_idf_svc::mdns::EspMdns;

/// Hostname = the crate name. Rename the project (`scripts/dev.sh init`) and this follows.
pub const HOSTNAME: &str = env!("CARGO_PKG_NAME");

/// Keep the returned handle alive: dropping it stops the responder.
pub fn start() -> Result<EspMdns> {
    let mut mdns = EspMdns::take()?;
    mdns.set_hostname(HOSTNAME)?;
    mdns.set_instance_name(HOSTNAME)?;
    mdns.add_service(None, "_http", "_tcp", 80, &[("path", "/")])?;
    log::info!("mDNS: http://{HOSTNAME}.local");
    Ok(mdns)
}
