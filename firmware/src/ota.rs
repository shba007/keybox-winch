//! Firmware updates and the on-device admin page.
//!
//!   GET  /admin               admin page: update, upload, forget Wi-Fi
//!   GET  /api/update          {"name","current","latest","phase","progress","error","upload"}
//!   POST /api/update/check    look up the latest GitHub release (no token needed)
//!   POST /api/update/install  download the latest release's `.ota.bin` and flash it (no token needed:
//!                             it can only install the project's own published release, over TLS)
//!   POST /api/ota             flash the uploaded image; needs the admin token in `X-OTA-Token`
//!   POST /api/wifi/forget     forget the saved network and reboot into setup; needs the token
//!
//! The admin token is either the one entered in the Wi-Fi setup page (stored in NVS) or the
//! `OTA_TOKEN` compiled in from `.env` (what `scripts/dev.sh ota` uses). With neither, uploading is
//! disabled. The new image is confirmed once it boots and serves requests (`mark_valid`).

use std::sync::Mutex;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use esp_idf_svc::http::client::{Configuration as ClientConfig, EspHttpConnection};
use esp_idf_svc::http::server::EspHttpServer;
use esp_idf_svc::http::Method;
use esp_idf_svc::io::Write;
use esp_idf_svc::ota::EspOta;

use crate::store;

const NAME: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const TOKEN: &str = env!("OTA_TOKEN");
const ADMIN_HTML: &str = include_str!("admin.html");
const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

/// A token is usable when it is set and is not the `.env.example` placeholder.
const fn usable(token: &str) -> bool {
    let t = token.as_bytes();
    let placeholder = b"change-me";
    if t.is_empty() {
        return false;
    }
    if t.len() != placeholder.len() {
        return true;
    }
    let mut i = 0;
    while i < t.len() {
        if t[i] != placeholder[i] {
            return true;
        }
        i += 1;
    }
    false
}
const BUILD_TOKEN: bool = usable(TOKEN);

/// Constant-time comparison so response timing does not leak the token.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn stored_token() -> Option<String> {
    store::get("token").filter(|t| t.len() >= 8)
}

fn upload_enabled() -> bool {
    BUILD_TOKEN || stored_token().is_some()
}

fn authorized(given: Option<&str>) -> bool {
    let Some(given) = given else { return false };
    stored_token().is_some_and(|t| same(t.as_bytes(), given.as_bytes()))
        || (BUILD_TOKEN && same(TOKEN.as_bytes(), given.as_bytes()))
}

/// Tell the bootloader this image works. Call once the app is up (Wi-Fi connected, server running).
pub fn mark_valid() {
    if let Ok(mut ota) = EspOta::new() {
        let _ = ota.mark_running_slot_valid();
    }
}

// ── update from the latest GitHub release ───────────────────────────────────────────────────

#[derive(Default)]
struct Update {
    /// idle | checking | downloading | rebooting | error
    phase: &'static str,
    latest: Option<String>,
    progress: u8,
    error: Option<String>,
}

static UPDATE: Mutex<Update> = Mutex::new(Update {
    phase: "idle",
    latest: None,
    progress: 0,
    error: None,
});

fn repo_slug() -> Result<&'static str> {
    REPOSITORY
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .strip_prefix("https://github.com/")
        .ok_or_else(|| {
            anyhow!("set `repository = \"https://github.com/<owner>/<repo>\"` in Cargo.toml")
        })
}

fn open(url: &str, accept: &str) -> Result<EspHttpConnection> {
    let mut conn = EspHttpConnection::new(&ClientConfig {
        buffer_size: Some(4096),
        buffer_size_tx: Some(2048),
        timeout: Some(Duration::from_secs(30)),
        crt_bundle_attach: Some(esp_idf_svc::sys::esp_crt_bundle_attach),
        ..Default::default()
    })?;
    conn.initiate_request(
        Method::Get,
        url,
        &[("Accept", accept), ("User-Agent", NAME)],
    )?;
    conn.initiate_response()?;
    if conn.status() != 200 {
        bail!("GitHub answered {} for {url}", conn.status());
    }
    Ok(conn)
}

/// Tag name of the newest published release. `tag_name` sits near the top of the JSON, so the
/// first few KB are enough; no JSON parser needed.
fn latest_tag(repo: &str) -> Result<String> {
    let mut conn = open(
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
        "application/vnd.github+json",
    )?;
    let mut buf = vec![0u8; 8192];
    let mut len = 0;
    while len < buf.len() {
        let n = conn
            .read(&mut buf[len..])
            .map_err(|e| anyhow!("read: {e:?}"))?;
        if n == 0 {
            break;
        }
        len += n;
    }
    let text = String::from_utf8_lossy(&buf[..len]);
    let after = &text[text
        .find("\"tag_name\"")
        .ok_or_else(|| anyhow!("no release found"))?
        + 10..];
    let after = &after[after
        .find('"')
        .ok_or_else(|| anyhow!("unexpected GitHub reply"))?
        + 1..];
    Ok(after[..after
        .find('"')
        .ok_or_else(|| anyhow!("unexpected GitHub reply"))?]
        .to_owned())
}

fn download_and_flash(repo: &str, tag: &str) -> Result<()> {
    let mut conn = open(
        &format!("https://github.com/{repo}/releases/download/{tag}/{NAME}-{tag}.ota.bin"),
        "application/octet-stream",
    )?;
    let total: usize = conn
        .header("Content-Length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut ota = EspOta::new()?;
    let mut update = ota.initiate_update()?;
    let mut buf = [0u8; 4096];
    let mut done = 0usize;
    loop {
        let n = conn
            .read(&mut buf)
            .map_err(|e| anyhow!("download: {e:?}"))?;
        if n == 0 {
            break;
        }
        if done == 0 && buf[0] != 0xE9 {
            bail!("the release asset is not an ESP app image");
        }
        update.write(&buf[..n])?;
        done += n;
        if let Some(pct) = (done * 100).checked_div(total) {
            UPDATE.lock().unwrap().progress = pct.min(100) as u8;
        }
    }
    if total > 0 && done != total {
        bail!("download ended early ({done} of {total} bytes)");
    }
    update.complete()?;
    log::info!("Update: {done} bytes written from release {tag}");
    Ok(())
}

fn run_update(install: bool) -> Result<()> {
    let repo = repo_slug()?;
    let tag = latest_tag(repo)?;
    UPDATE.lock().unwrap().latest = Some(tag.clone());
    if !install {
        UPDATE.lock().unwrap().phase = "idle";
        return Ok(());
    }
    download_and_flash(repo, &tag)?;
    UPDATE.lock().unwrap().phase = "rebooting";
    std::thread::sleep(Duration::from_secs(2));
    esp_idf_svc::hal::reset::restart();
}

/// Start a check or an install in the background. False when one is already running.
fn start_worker(install: bool) -> bool {
    {
        let mut u = UPDATE.lock().unwrap();
        if matches!(u.phase, "checking" | "downloading" | "rebooting") {
            return false;
        }
        u.phase = if install { "downloading" } else { "checking" };
        u.progress = 0;
        u.error = None;
    }
    std::thread::Builder::new()
        .name("update".into())
        .stack_size(20 * 1024) // TLS handshake
        .spawn(move || {
            if let Err(e) = run_update(install) {
                log::error!("Update failed: {e:#}");
                let mut u = UPDATE.lock().unwrap();
                u.phase = "error";
                u.error = Some(format!("{e:#}"));
            }
        })
        .is_ok()
}

fn update_json() -> String {
    let u = UPDATE.lock().unwrap();
    serde_json::json!({
        "name": NAME,
        "current": VERSION,
        "latest": u.latest,
        "phase": if u.phase.is_empty() { "idle" } else { u.phase },
        "progress": u.progress,
        "error": u.error,
        "upload": upload_enabled(),
    })
    .to_string()
}

// ── HTTP routes ─────────────────────────────────────────────────────────────────────────────

pub fn register(server: &mut EspHttpServer<'static>) -> Result<()> {
    if !upload_enabled() {
        log::warn!("Firmware upload disabled until an admin token is set (Wi-Fi setup page)");
    }

    server.fn_handler("/admin", Method::Get, |req| {
        req.into_response(200, None, &[("Content-Type", "text/html; charset=utf-8")])?
            .write_all(ADMIN_HTML.as_bytes())?;
        Ok::<(), anyhow::Error>(())
    })?;

    server.fn_handler("/api/update", Method::Get, |req| {
        req.into_response(200, None, JSON)?
            .write_all(update_json().as_bytes())?;
        Ok::<(), anyhow::Error>(())
    })?;

    for (path, install) in [("/api/update/check", false), ("/api/update/install", true)] {
        server.fn_handler(path, Method::Post, move |req| {
            let started = start_worker(install);
            let code = if started { 202 } else { 409 };
            req.into_response(code, None, JSON)?
                .write_all(update_json().as_bytes())?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    server.fn_handler("/api/wifi/forget", Method::Post, |req| {
        if !authorized(req.header("X-OTA-Token")) {
            req.into_response(401, Some("Unauthorized"), &[])?
                .write_all(b"unauthorized")?;
            return Ok::<(), anyhow::Error>(());
        }
        store::remove("ssid");
        store::remove("pass");
        store::remove("last_error");
        req.into_response(200, None, &[])?.write_all(b"ok")?;
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(1));
            esp_idf_svc::hal::reset::restart();
        });
        Ok(())
    })?;

    server.fn_handler("/api/ota", Method::Post, |mut req| {
        if !authorized(req.header("X-OTA-Token")) {
            req.into_response(401, Some("Unauthorized"), &[])?
                .write_all(b"unauthorized")?;
            return Ok::<(), anyhow::Error>(());
        }

        let mut buf = [0u8; 2048];
        let first = req.read(&mut buf).map_err(|e| anyhow!("read: {e:?}"))?;
        // 0xE9 is the ESP image magic byte: refuse obvious non-firmware early.
        if first == 0 || buf[0] != 0xE9 {
            req.into_response(400, Some("Bad Request"), &[])?
                .write_all(b"not an ESP app image (use the .ota.bin file)")?;
            return Ok(());
        }

        let mut ota = EspOta::new()?;
        let mut update = ota.initiate_update()?;
        let mut total = first;
        let result: Result<()> = (|| {
            update.write(&buf[..first])?;
            loop {
                let n = req.read(&mut buf).map_err(|e| anyhow!("read: {e:?}"))?;
                if n == 0 {
                    return Ok(());
                }
                update.write(&buf[..n])?;
                total += n;
            }
        })();

        match result.and_then(|()| update.complete().map_err(Into::into)) {
            Ok(()) => {
                log::info!("OTA: {total} bytes written, rebooting");
                req.into_response(200, Some("OK"), &[])?
                    .write_all(b"ok, rebooting")?;
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_secs(1));
                    esp_idf_svc::hal::reset::restart();
                });
            }
            Err(e) => {
                log::error!("OTA failed: {e:#}");
                req.into_response(500, Some("Internal Server Error"), &[])?
                    .write_all(format!("update failed: {e}").as_bytes())?;
            }
        }
        Ok(())
    })?;
    Ok(())
}
