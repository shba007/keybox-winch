//! Tiny key-value store for settings entered at runtime (Wi-Fi credentials, admin token).
//! Lives in the `device` namespace of the default NVS partition, so it survives OTA updates.

use std::sync::OnceLock;

use anyhow::{anyhow, Result};
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};

static PART: OnceLock<EspDefaultNvsPartition> = OnceLock::new();

/// Call once at boot with a clone of the default NVS partition.
pub fn init(part: EspDefaultNvsPartition) {
    let _ = PART.set(part);
}

fn open() -> Option<EspNvs<NvsDefault>> {
    EspNvs::new(PART.get()?.clone(), "device", true).ok()
}

pub fn get(key: &str) -> Option<String> {
    let nvs = open()?;
    let mut buf = [0u8; 130];
    nvs.get_str(key, &mut buf).ok().flatten().map(str::to_owned)
}

pub fn set(key: &str, value: &str) -> Result<()> {
    let nvs = open().ok_or_else(|| anyhow!("NVS is not available"))?;
    nvs.set_str(key, value)?;
    Ok(())
}

pub fn remove(key: &str) {
    if let Some(nvs) = open() {
        let _ = nvs.remove(key);
    }
}
