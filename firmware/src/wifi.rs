//! Wi-Fi with first-run provisioning.
//!
//! Nothing is baked into the firmware. Credentials live in NVS (see `store.rs`):
//!   * saved network found and reachable  -> station mode, `connect` returns the driver;
//!   * nothing saved, or the join failed  -> WPA2 access point `<project>-setup` (password
//!     `<project>@123`) with a captive portal at http://192.168.1.1: pick a network from the scan,
//!     type its password, save. The board then reboots and joins it. While in setup mode it retries
//!     the saved network every 5 minutes.

use std::net::{Ipv4Addr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::http::server::{Configuration as HttpConfig, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::io::{Read, Write};
use esp_idf_svc::ipv4::{Configuration as IpConfiguration, Mask, RouterConfiguration, Subnet};
use esp_idf_svc::netif::{EspNetif, NetifConfiguration};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{
    AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi,
};

use crate::store;

const NAME: &str = env!("CARGO_PKG_NAME");
const PORTAL_HTML: &str = include_str!("portal.html");
const JOIN_TIMEOUT: Duration = Duration::from_secs(20);
/// The setup network's address. Fixed, so the instructions never change.
const PORTAL_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);
const JSON: &[(&str, &str)] = &[("Content-Type", "application/json")];

type Driver = BlockingWifi<EspWifi<'static>>;

fn client_config(ssid: &str, pass: &str) -> ClientConfiguration {
    ClientConfiguration {
        ssid: ssid.try_into().unwrap_or_default(),
        password: pass.try_into().unwrap_or_default(),
        auth_method: if pass.is_empty() {
            AuthMethod::None
        } else {
            AuthMethod::WPA2Personal
        },
        ..Default::default()
    }
}

/// Join a network and wait (bounded) for an IP address.
fn join(wifi: &mut Driver, ssid: &str, pass: &str) -> Result<()> {
    wifi.set_configuration(&Configuration::Client(client_config(ssid, pass)))?;
    wifi.start()?;
    wifi.wifi_mut().connect()?;
    let until = Instant::now() + JOIN_TIMEOUT;
    while Instant::now() < until {
        if wifi.is_connected()?
            && wifi.wifi().sta_netif().get_ip_info()?.ip != Ipv4Addr::UNSPECIFIED
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(anyhow!(
        "could not join '{ssid}': wrong password or out of range"
    ))
}

/// Connect with the saved credentials, or run the setup portal (which never returns: it
/// reboots once the user has saved a network). Keep the returned handle alive.
pub fn connect(
    modem: Modem<'static>,
    sys_loop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
) -> Result<Driver> {
    store::init(nvs.clone());
    let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, sys_loop.clone(), Some(nvs))?, sys_loop)?;

    if let Some(ssid) = store::get("ssid") {
        let pass = store::get("pass").unwrap_or_default();
        log::info!("Wi-Fi: joining '{ssid}'");
        match join(&mut wifi, &ssid, &pass) {
            Ok(()) => {
                let ip = wifi.wifi().sta_netif().get_ip_info()?.ip;
                store::remove("last_error");
                log::info!("Wi-Fi connected, IP: {ip}");
                return Ok(wifi);
            }
            Err(e) => {
                log::warn!("Wi-Fi: {e:#}");
                let _ = store::set("last_error", &e.to_string());
                let _ = wifi.wifi_mut().disconnect();
                let _ = wifi.wifi_mut().stop();
            }
        }
    }
    portal(wifi)
}

#[derive(Clone)]
struct Network {
    ssid: String,
    rssi: i8,
    secure: bool,
}

/// Scan and keep the strongest entry per SSID, strongest first.
fn scan(wifi: &mut Driver) -> Vec<Network> {
    let mut nets: Vec<Network> = Vec::new();
    for ap in wifi.scan().unwrap_or_default() {
        let ssid = ap.ssid.to_string();
        if ssid.is_empty() {
            continue;
        }
        let secure = !matches!(ap.auth_method, Some(AuthMethod::None) | None);
        match nets.iter_mut().find(|n| n.ssid == ssid) {
            Some(n) if n.rssi >= ap.signal_strength => {}
            Some(n) => {
                n.rssi = ap.signal_strength;
                n.secure = secure;
            }
            None => nets.push(Network {
                ssid,
                rssi: ap.signal_strength,
                secure,
            }),
        }
    }
    nets.sort_by_key(|n| std::cmp::Reverse(n.rssi));
    nets
}

fn networks_json(nets: &[Network]) -> String {
    let list: Vec<_> = nets
        .iter()
        .map(|n| serde_json::json!({ "ssid": n.ssid, "rssi": n.rssi, "secure": n.secure }))
        .collect();
    serde_json::Value::Array(list).to_string()
}

fn read_body<R: Read>(req: &mut R, limit: usize) -> Vec<u8>
where
    R::Error: core::fmt::Debug,
{
    let mut body = Vec::new();
    let mut buf = [0u8; 256];
    while body.len() < limit {
        match req.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => body.extend_from_slice(&buf[..n]),
        }
    }
    body
}

/// Answer every DNS query with our own address so phones open the setup page automatically.
fn dns_catch_all() {
    let Ok(sock) = UdpSocket::bind("0.0.0.0:53") else {
        log::warn!("captive DNS: cannot bind port 53");
        return;
    };
    let mut buf = [0u8; 512];
    loop {
        let Ok((n, src)) = sock.recv_from(&mut buf) else {
            continue;
        };
        if n < 17 {
            continue;
        }
        // Question section: labels, a zero byte, then type and class (4 bytes).
        let mut i = 12;
        while i < n && buf[i] != 0 {
            i += buf[i] as usize + 1;
        }
        let qend = i + 5;
        if qend > n {
            continue;
        }
        let is_a = u16::from_be_bytes([buf[i + 1], buf[i + 2]]) == 1;
        let mut out = Vec::with_capacity(qend + 16);
        out.extend_from_slice(&buf[..2]); // id
        out.extend_from_slice(&[0x81, 0x80]); // response, recursion available
        out.extend_from_slice(&buf[4..6]); // question count
        out.extend_from_slice(&[0, u8::from(is_a), 0, 0, 0, 0]); // answers, authority, additional
        out.extend_from_slice(&buf[12..qend]);
        if is_a {
            out.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
            out.extend_from_slice(&PORTAL_IP.octets());
        }
        let _ = sock.send_to(&out, src);
    }
}

fn error(
    req: esp_idf_svc::http::server::Request<&mut esp_idf_svc::http::server::EspHttpConnection<'_>>,
    code: u16,
    msg: &str,
) -> Result<()> {
    let mut resp = req.into_response(code, None, JSON)?;
    resp.write_all(serde_json::json!({ "error": msg }).to_string().as_bytes())?;
    Ok(())
}

fn portal(mut wifi: Driver) -> Result<Driver> {
    let ap_ssid = format!("{NAME}-setup");
    let ap_pass = format!("{NAME}@123");

    // Serve 192.168.1.1/24 and hand out ourselves as the DNS server. Without the DNS offer phones
    // treat the network as broken, switch back to mobile data and the page never loads.
    wifi.wifi_mut()
        .swap_netif_ap(EspNetif::new_with_conf(&NetifConfiguration {
            ip_configuration: Some(IpConfiguration::Router(RouterConfiguration {
                subnet: Subnet {
                    gateway: PORTAL_IP,
                    mask: Mask(24),
                },
                dhcp_enabled: true,
                dns: Some(PORTAL_IP),
                secondary_dns: None,
            })),
            // The stock AP netif already owns "WIFI_AP_DEF"; a second one needs its own key.
            key: "WIFI_AP_PORTAL".try_into().unwrap(),
            ..NetifConfiguration::wifi_default_router()
        })?)?;

    wifi.set_configuration(&Configuration::Mixed(
        ClientConfiguration::default(),
        AccessPointConfiguration {
            ssid: ap_ssid.as_str().try_into().unwrap_or_default(),
            auth_method: AuthMethod::WPA2Personal,
            password: ap_pass.as_str().try_into().unwrap_or_default(),
            channel: 1,
            max_connections: 4,
            ..Default::default()
        },
    ))?;
    wifi.start()?;
    log::info!(
        "Wi-Fi setup: join '{ap_ssid}' (password '{ap_pass}'), then open http://{PORTAL_IP}"
    );

    let networks = Arc::new(Mutex::new(scan(&mut wifi)));
    let wifi = Arc::new(Mutex::new(wifi));

    std::thread::Builder::new()
        .name("dns".into())
        .stack_size(6144)
        .spawn(dns_catch_all)?;

    let mut server = EspHttpServer::new(&HttpConfig {
        stack_size: 10240,
        uri_match_wildcard: true,
        ..Default::default()
    })?;

    let cached = Arc::clone(&networks);
    server.fn_handler("/api/wifi/scan", Method::Get, move |req| {
        let body = networks_json(&cached.lock().unwrap());
        req.into_response(200, None, JSON)?
            .write_all(body.as_bytes())?;
        Ok::<(), anyhow::Error>(())
    })?;

    let cached = Arc::clone(&networks);
    let driver = Arc::clone(&wifi);
    server.fn_handler("/api/wifi/scan", Method::Post, move |req| {
        let fresh = scan(&mut driver.lock().unwrap());
        *cached.lock().unwrap() = fresh;
        let body = networks_json(&cached.lock().unwrap());
        req.into_response(200, None, JSON)?
            .write_all(body.as_bytes())?;
        Ok::<(), anyhow::Error>(())
    })?;

    server.fn_handler("/api/wifi/state", Method::Get, move |req| {
        let body = serde_json::json!({ "name": NAME, "error": store::get("last_error") });
        req.into_response(200, None, JSON)?
            .write_all(body.to_string().as_bytes())?;
        Ok::<(), anyhow::Error>(())
    })?;

    server.fn_handler("/api/wifi/save", Method::Post, move |mut req| {
        let body = read_body(&mut req, 512);
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else {
            return error(req, 400, "invalid request");
        };
        let text = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_owned();
        let (ssid, pass, token) = (text("ssid"), text("password"), text("token"));
        if ssid.is_empty() || ssid.len() > 32 {
            return error(req, 400, "enter the network name (1-32 characters)");
        }
        if !pass.is_empty() && !(8..=63).contains(&pass.len()) {
            return error(req, 400, "the password must be 8-63 characters");
        }
        if !token.is_empty() && !(8..=64).contains(&token.len()) {
            return error(req, 400, "the admin token must be 8-64 characters");
        }
        store::set("ssid", &ssid)?;
        store::set("pass", &pass)?;
        if !token.is_empty() {
            store::set("token", &token)?;
        }
        store::remove("last_error");
        req.into_response(200, None, JSON)?
            .write_all(br#"{"ok":true}"#)?;
        log::info!("Wi-Fi setup: saved '{ssid}', rebooting");
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(1500));
            esp_idf_svc::hal::reset::restart();
        });
        Ok(())
    })?;

    // Every other path (including the OS connectivity probes) gets the setup page. Registered
    // last: the first matching handler wins.
    server.fn_handler("/*", Method::Get, move |req| {
        // OS captive-portal probes ask for their own host name: bounce those to the portal so the
        // phone opens the setup page by itself.
        let host = req.header("Host").unwrap_or("");
        if host != PORTAL_IP.to_string() {
            let target = format!("http://{PORTAL_IP}/");
            req.into_response(302, Some("Found"), &[("Location", target.as_str())])?
                .write_all(b"setup portal")?;
            return Ok::<(), anyhow::Error>(());
        }
        let page = PORTAL_HTML.replace("{{NAME}}", NAME);
        req.into_response(200, None, &[("Content-Type", "text/html; charset=utf-8")])?
            .write_all(page.as_bytes())?;
        Ok::<(), anyhow::Error>(())
    })?;

    // Stay here. If a saved network exists (it just was not reachable), try it again every 5 min.
    loop {
        std::thread::sleep(Duration::from_secs(300));
        if store::get("ssid").is_some() {
            log::info!("Wi-Fi setup: retrying the saved network");
            esp_idf_svc::hal::reset::restart();
        }
    }
}
