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

mod mdns;
mod ota;
mod store;
mod wifi;

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

const ACCESS_CODE: &str = env!("ACCESS_CODE");

const SESSION_DURATION: Duration = Duration::from_secs(120);
const MOTOR_MAX_DURATION: Duration = Duration::from_secs(50);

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
}

impl AppState {
    fn refresh_timers(&mut self) {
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
        self.in1.set_low()?;
        self.in2.set_low()?;
        self.motor_state = next_state;
        self.motor_until = None;
        Ok(())
    }

    fn start_lower(&mut self) -> Result<()> {
        self.in1.set_low()?;
        self.in2.set_high()?;
        self.motor_state = MotorState::Lowering;
        self.motor_until = Some(Instant::now() + MOTOR_MAX_DURATION);
        Ok(())
    }

    fn start_raise(&mut self) -> Result<()> {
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
            "{{\"unlocked\":{},\"session_remaining_s\":{},\"motor_state\":\"{}\",\"motor_remaining_s\":{}}}",
            unlocked,
            session_remaining_s,
            self.motor_state.as_str(),
            motor_remaining_s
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
        ..Default::default()
    })?;

    if let Some((_, mime, bytes)) = WEB_ASSETS.iter().find(|(p, _, _)| *p == "/index.html") {
        let mime = *mime;
        let bytes = *bytes;
        server.fn_handler("/", Method::Get, move |req| {
            let mut resp = req.into_response(200, Some("OK"), &[("Content-Type", mime)])?;
            resp.write_all(bytes)?;
            Ok::<(), anyhow::Error>(())
        })?;
    }

    for &(url_path, mime, bytes) in WEB_ASSETS {
        server.fn_handler(url_path, Method::Get, move |req| {
            let mut resp = req.into_response(
                200,
                Some("OK"),
                &[
                    ("Content-Type", mime),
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

    println!(
        "[INFO] HTTP server registered {} embedded web asset(s) + control API.",
        WEB_ASSETS.len()
    );
    Ok(server)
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

    let state = Arc::new(Mutex::new(AppState {
        in1,
        in2,
        unlocked_until: None,
        motor_state: MotorState::Idle,
        motor_until: None,
    }));

    // Saved network, or the first-run setup portal (see wifi.rs); only returns once online.
    let _wifi = wifi::connect(peripherals.modem, sys_loop, nvs)?;

    let _mdns = mdns::start()?;

    let mut server = start_http_server(Arc::clone(&state))?;
    ota::register(&mut server)?;
    ota::mark_valid();

    loop {
        if let Ok(mut guard) = state.lock() {
            guard.refresh_timers();
        }
        FreeRtos::delay_ms(250);
    }
}
