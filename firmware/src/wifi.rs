//! Wi-Fi: the board is its own access point and never joins another network.
//!
//! WPA2 network `<project>` (password `<project>@123`) at a fixed address, http://192.168.1.1. A DNS
//! catch-all makes phones pop the page open by themselves (see `captive_redirect` in main.rs).

use std::net::{Ipv4Addr, UdpSocket};

use anyhow::Result;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::ipv4::{Configuration as IpConfiguration, Mask, RouterConfiguration, Subnet};
use esp_idf_svc::netif::{EspNetif, NetifConfiguration};
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{
    AccessPointConfiguration, AuthMethod, BlockingWifi, Configuration, EspWifi,
};

use crate::store;

const NAME: &str = env!("CARGO_PKG_NAME");
/// The network's address. Fixed, so the instructions never change.
pub const AP_IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 1);

type Driver = BlockingWifi<EspWifi<'static>>;

/// Answer every DNS query with our own address so phones open the app automatically.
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
            out.extend_from_slice(&AP_IP.octets());
        }
        let _ = sock.send_to(&out, src);
    }
}

/// Start the access point. Keep the returned handle alive.
pub fn start_ap(
    modem: Modem<'static>,
    sys_loop: EspSystemEventLoop,
    nvs: EspDefaultNvsPartition,
) -> Result<Driver> {
    store::init(nvs.clone());
    let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, sys_loop.clone(), Some(nvs))?, sys_loop)?;
    let ap_pass = format!("{NAME}@123");

    // Serve 192.168.1.1/24 and hand out ourselves as the DNS server. Without the DNS offer phones
    // treat the network as broken, switch back to mobile data and the page never loads.
    wifi.wifi_mut()
        .swap_netif_ap(EspNetif::new_with_conf(&NetifConfiguration {
            ip_configuration: Some(IpConfiguration::Router(RouterConfiguration {
                subnet: Subnet {
                    gateway: AP_IP,
                    mask: Mask(24),
                },
                dhcp_enabled: true,
                dns: Some(AP_IP),
                secondary_dns: None,
            })),
            // The stock AP netif already owns "WIFI_AP_DEF"; a second one needs its own key.
            key: "WIFI_AP_APP".try_into().unwrap(),
            ..NetifConfiguration::wifi_default_router()
        })?)?;

    wifi.set_configuration(&Configuration::AccessPoint(AccessPointConfiguration {
        ssid: NAME.try_into().unwrap_or_default(),
        auth_method: AuthMethod::WPA2Personal,
        password: ap_pass.as_str().try_into().unwrap_or_default(),
        channel: 1,
        max_connections: 4,
        ..Default::default()
    }))?;
    wifi.start()?;
    log::info!("Wi-Fi: join '{NAME}' (password '{ap_pass}'), then open http://{AP_IP}");

    std::thread::Builder::new()
        .name("dns".into())
        .stack_size(6144)
        .spawn(dns_catch_all)?;
    Ok(wifi)
}
