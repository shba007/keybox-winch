use anyhow::Result;
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{Output, PinDriver};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::http::server::{Configuration as HttpConfig, EspHttpServer};
use esp_idf_svc::http::Method;
use esp_idf_svc::io::Write;
use esp_idf_svc::log::EspLogger;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod ota;
mod store;
mod wifi;

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

const ACCESS_CODE: &str = env!("ACCESS_CODE");

const SESSION_DURATION: Duration = Duration::from_secs(120);
const MOTOR_MAX_DURATION: Duration = Duration::from_secs(50);
/// Seconds a full trip is assumed to take until the user calibrates it.
const DEFAULT_TRAVEL_S: f32 = 50.0;
/// A calibration run shorter than this is a mistake, not a trip.
const MIN_TRAVEL_S: f32 = 3.0;

#[derive(Copy, Clone, PartialEq, Eq)]
enum MotorState {
    Idle,
    Lowering,
    Stopped,
    Raising,
}

impl MotorState {
    fn as_str(self) -> &'static str {
        match self {
            MotorState::Idle => "idle",
            MotorState::Lowering => "lowering",
            MotorState::Stopped => "stopped",
            MotorState::Raising => "raising",
        }
    }
}

struct AppState {
    in1: PinDriver<'static, Output>,
    in2: PinDriver<'static, Output>,
    unlocked_until: Option<Instant>,
    motor_state: MotorState,
    motor_until: Option<Instant>,
    /// Estimated basket depth, 0 (balcony) to 100 (ground). There is no sensor: it is dead-reckoned
    /// from how long the motor ran, using `travel_s`.
    position: f32,
    last_tick: Instant,
    /// Seconds a full trip takes, as measured by the calibration (kept in flash). `None` = never.
    travel_s: Option<f32>,
    calibrating: bool,
    /// Seconds lowered since the calibration's "top" mark.
    cal_s: f32,
}

impl AppState {
    /// Move `position` (and the calibration timer) by the time the motor has run since the last call.
    fn integrate(&mut self) {
        let now = Instant::now();
        let upto = self.motor_until.map_or(now, |u| u.min(now));
        let dt = upto.saturating_duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        let dir = match self.motor_state {
            MotorState::Lowering => 1.0,
            MotorState::Raising => -1.0,
            _ => return,
        };
        let rate = 100.0 / self.travel_s.unwrap_or(DEFAULT_TRAVEL_S);
        self.position = (self.position + dir * rate * dt).clamp(0.0, 100.0);
        if self.calibrating {
            self.cal_s = (self.cal_s + dir * dt).max(0.0);
        }
    }

    fn calibrate_top(&mut self) {
        let _ = self.stop_motor(MotorState::Stopped);
        self.position = 0.0;
        self.cal_s = 0.0;
        self.calibrating = true;
        let _ = store::set("pos", "0.0");
    }

    fn calibrate_bottom(&mut self) -> Result<(), &'static str> {
        self.integrate();
        if !self.calibrating || self.cal_s < MIN_TRAVEL_S {
            return Err("Mark the top, then lower the basket to the ground first.");
        }
        let _ = self.stop_motor(MotorState::Stopped);
        self.travel_s = Some(self.cal_s);
        self.position = 100.0;
        self.calibrating = false;
        let _ = store::set("travel", &format!("{:.2}", self.cal_s));
        let _ = store::set("pos", "100.0");
        Ok(())
    }

    fn refresh_timers(&mut self) {
        self.integrate();
        let now = Instant::now();
        if let Some(until) = self.motor_until {
            if now >= until {
                let _ = self.stop_motor(MotorState::Stopped);
            }
        }
        if let Some(until) = self.unlocked_until {
            if now >= until {
                self.unlocked_until = None;
                let _ = self.stop_motor(MotorState::Idle);
            }
        }
    }

    fn is_unlocked(&self) -> bool {
        self.unlocked_until
            .map(|u| Instant::now() < u)
            .unwrap_or(false)
    }

    fn stop_motor(&mut self, next_state: MotorState) -> Result<()> {
        self.integrate();
        self.in1.set_low()?;
        self.in2.set_low()?;
        self.motor_state = next_state;
        self.motor_until = None;
        let _ = store::set("pos", &format!("{:.1}", self.position));
        Ok(())
    }

    fn start_lower(&mut self) -> Result<()> {
        self.integrate();
        self.in1.set_low()?;
        self.in2.set_high()?;
        self.motor_state = MotorState::Lowering;
        self.motor_until = Some(Instant::now() + MOTOR_MAX_DURATION);
        Ok(())
    }

    fn start_raise(&mut self) -> Result<()> {
        self.integrate();
        self.in2.set_low()?;
        self.in1.set_high()?;
        self.motor_state = MotorState::Raising;
        self.motor_until = Some(Instant::now() + MOTOR_MAX_DURATION);
        Ok(())
    }

    fn status_json(&mut self) -> String {
        self.refresh_timers();
        let now = Instant::now();
        let unlocked = self.is_unlocked();
        let session_remaining_s = self
            .unlocked_until
            .and_then(|u| u.checked_duration_since(now))
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let motor_remaining_s = self
            .motor_until
            .and_then(|u| u.checked_duration_since(now))
            .map(|d| d.as_secs())
            .unwrap_or(0);

        format!(
            "{{\"unlocked\":{},\"session_remaining_s\":{},\"motor_state\":\"{}\",\"motor_remaining_s\":{},\"position\":{:.1},\"travel_s\":{:.2},\"calibrating\":{},\"cal_s\":{:.1}}}",
            unlocked,
            session_remaining_s,
            self.motor_state.as_str(),
            motor_remaining_s,
            self.position,
            self.travel_s.unwrap_or(0.0),
            self.calibrating,
            self.cal_s
        )
    }
}

fn extract_code(body: &str) -> Option<String> {
    let digits: String = body.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() == 6 {
        Some(digits)
    } else {
        None
    }
}

fn start_http_server(state: Arc<Mutex<AppState>>) -> Result<EspHttpServer<'static>> {
    let mut server = EspHttpServer::new(&HttpConfig {
        stack_size: 10240, // the OTA upload handler needs more than the 6 KB default
        uri_match_wildcard: true,
        ..Default::default()
    })?;

    if let Some((_, mime, gzip, bytes)) = WEB_ASSETS.iter().find(|(p, ..)| *p == "/index.html") {
        let (mime, gzip, bytes) = (*mime, *gzip, *bytes);
        server.fn_handler("/", Method::Get, move |req| {
            let mut resp = req.into_response(
                200,
                Some("OK"),
                &[
                    ("Content-Type", mime),
                    ("Content-Encoding", if gzip { "gzip" } else { "identity" }),
                ],
            )?;
            resp.write_all(bytes)?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    for &(url_path, mime, gzip, bytes) in WEB_ASSETS {
        server.fn_handler(url_path, Method::Get, move |req| {
            let mut resp = req.into_response(
                200,
                Some("OK"),
                &[
                    ("Content-Type", mime),
                    ("Content-Encoding", if gzip { "gzip" } else { "identity" }),
                    ("Cache-Control", "public, max-age=3600"),
                ],
            )?;
            resp.write_all(bytes)?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    {
        let st = Arc::clone(&state);
        server.fn_handler("/api/status", Method::Get, move |req| {
            let json = st.lock().unwrap().status_json();
            let mut resp =
                req.into_response(200, Some("OK"), &[("Content-Type", "application/json")])?;
            resp.write_all(json.as_bytes())?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    {
        let st = Arc::clone(&state);
        server.fn_handler("/api/unlock", Method::Post, move |mut req| {
            let mut buf = [0u8; 128];
            let n = req.read(&mut buf)?;
            let body = core::str::from_utf8(&buf[..n]).unwrap_or("");
            if extract_code(body).as_deref() == Some(ACCESS_CODE) {
                let mut guard = st.lock().unwrap();
                guard.unlocked_until = Some(Instant::now() + SESSION_DURATION);
                let json = guard.status_json();
                let mut resp =
                    req.into_response(200, Some("OK"), &[("Content-Type", "application/json")])?;
                resp.write_all(json.as_bytes())?;
            } else {
                let mut resp = req.into_response(
                    401,
                    Some("Unauthorized"),
                    &[("Content-Type", "text/plain")],
                )?;
                resp.write_all(b"Invalid access code.")?;
            }
            Ok::<(), anyhow::Error>(())
        })?;
    }

    {
        let st = Arc::clone(&state);
        server.fn_handler("/api/lock", Method::Post, move |req| {
            let mut guard = st.lock().unwrap();
            guard.unlocked_until = None;
            let _ = guard.stop_motor(MotorState::Idle);
            let json = guard.status_json();
            let mut resp =
                req.into_response(200, Some("OK"), &[("Content-Type", "application/json")])?;
            resp.write_all(json.as_bytes())?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    for (path, action) in [
        ("/api/lower", "lower"),
        ("/api/stop", "stop"),
        ("/api/raise", "raise"),
    ] {
        let st = Arc::clone(&state);
        server.fn_handler(path, Method::Post, move |req| {
            let mut guard = st.lock().unwrap();
            guard.refresh_timers();
            if !guard.is_unlocked() {
                let mut resp = req.into_response(
                    401,
                    Some("Unauthorized"),
                    &[("Content-Type", "text/plain")],
                )?;
                resp.write_all(b"Session locked.")?;
                return Ok::<(), anyhow::Error>(());
            }
            match action {
                "lower" => guard.start_lower()?,
                "raise" => guard.start_raise()?,
                _ => guard.stop_motor(MotorState::Stopped)?,
            }
            let json = guard.status_json();
            let mut resp =
                req.into_response(200, Some("OK"), &[("Content-Type", "application/json")])?;
            resp.write_all(json.as_bytes())?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    for (path, step) in [
        ("/api/calibrate/top", "top"),
        ("/api/calibrate/bottom", "bottom"),
        ("/api/calibrate/cancel", "cancel"),
    ] {
        let st = Arc::clone(&state);
        server.fn_handler(path, Method::Post, move |req| {
            let mut guard = st.lock().unwrap();
            guard.refresh_timers();
            if !guard.is_unlocked() {
                let mut resp = req.into_response(
                    401,
                    Some("Unauthorized"),
                    &[("Content-Type", "text/plain")],
                )?;
                resp.write_all(b"Session locked.")?;
                return Ok::<(), anyhow::Error>(());
            }
            let result = match step {
                "top" => {
                    guard.calibrate_top();
                    Ok(())
                }
                "bottom" => guard.calibrate_bottom(),
                _ => {
                    guard.calibrating = false;
                    Ok(())
                }
            };
            if let Err(msg) = result {
                let mut resp =
                    req.into_response(400, Some("Bad Request"), &[("Content-Type", "text/plain")])?;
                resp.write_all(msg.as_bytes())?;
                return Ok(());
            }
            let json = guard.status_json();
            let mut resp =
                req.into_response(200, Some("OK"), &[("Content-Type", "application/json")])?;
            resp.write_all(json.as_bytes())?;
            Ok(())
        })?;
    }

    println!(
        "[INFO] HTTP server registered {} embedded web asset(s) + control API.",
        WEB_ASSETS.len()
    );
    Ok(server)
}

/// Phones probe a made-up host name to detect a captive portal; answer anything not addressed to
/// our own IP with a redirect so the app opens by itself. Call last: exact paths registered
/// earlier win over this wildcard.
fn captive_redirect(server: &mut EspHttpServer<'static>) -> Result<()> {
    server.fn_handler("/*", Method::Get, |req| {
        let host = req.header("Host").unwrap_or("");
        let target = format!("http://{}/", wifi::AP_IP);
        if host != wifi::AP_IP.to_string() {
            req.into_response(302, Some("Found"), &[("Location", target.as_str())])?
                .write_all(b"redirecting")?;
        } else {
            req.into_response(404, Some("Not Found"), &[])?
                .write_all(b"not found")?;
        }
        Ok::<(), anyhow::Error>(())
    })?;
    Ok(())
}

fn main() -> Result<()> {
    esp_idf_svc::sys::link_patches();
    EspLogger::initialize_default();

    let peripherals = Peripherals::take()?;
    let sys_loop = EspSystemEventLoop::take()?;
    let nvs = EspDefaultNvsPartition::take()?;

    let mut in1 = PinDriver::output(peripherals.pins.gpio26)?;
    let mut in2 = PinDriver::output(peripherals.pins.gpio27)?;
    in1.set_low()?;
    in2.set_low()?;

    // The saved calibration and depth live in flash (read below, so open the store first).
    store::init(nvs.clone());

    let state = Arc::new(Mutex::new(AppState {
        in1,
        in2,
        unlocked_until: None,
        motor_state: MotorState::Idle,
        motor_until: None,
        position: store::get("pos")
            .and_then(|v| v.parse::<f32>().ok())
            .map_or(0.0, |v| v.clamp(0.0, 100.0)),
        last_tick: Instant::now(),
        travel_s: store::get("travel")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| *v >= MIN_TRAVEL_S),
        calibrating: false,
        cal_s: 0.0,
    }));

    // The board is its own access point (see wifi.rs): http://192.168.1.1
    let _wifi = wifi::start_ap(peripherals.modem, sys_loop, nvs)?;

    let mut server = start_http_server(Arc::clone(&state))?;
    ota::register(&mut server)?;
    captive_redirect(&mut server)?;
    ota::mark_valid();

    loop {
        if let Ok(mut guard) = state.lock() {
            guard.refresh_timers();
        }
        FreeRtos::delay_ms(250);
    }
}
