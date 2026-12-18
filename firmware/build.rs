use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// `ACCESS_CODE` from the dotenv file: a 6-digit PIN, defaulting to a placeholder.
fn parse_dotenv(path: &Path) -> String {
    let content = fs::read_to_string(path).unwrap_or_default();
    content
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("ACCESS_CODE=")
                .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
        })
        .filter(|s| s.len() == 6 && s.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_else(|| "123456".to_string())
}

fn collect_dist_files(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_dist_files(&path, root, out);
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((format!("/{rel}"), path));
        }
    }
}

fn content_type_for(url_path: &str) -> &'static str {
    if url_path.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if url_path.ends_with(".js") || url_path.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if url_path.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if url_path.ends_with(".svg") {
        "image/svg+xml"
    } else if url_path.ends_with(".json") {
        "application/json"
    } else if url_path.ends_with(".wasm") {
        "application/wasm"
    } else if url_path.ends_with(".png") {
        "image/png"
    } else if url_path.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

fn main() {
    embuild::espidf::sysenv::output();

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir
        .parent()
        .expect("firmware has parent monorepo dir");

    // 1. Build-time settings from keybox-winch/.env (the access code and the optional OTA token).
    // CI and release builds have no .env: fall back to the placeholders in .env.example so the
    // published firmware never contains real secrets. Wi-Fi is entered on the device, not here.
    let mut env_path = repo_root.join(".env");
    if !env_path.exists() {
        env_path = repo_root.join(".env.example");
    }
    println!("cargo:rerun-if-changed={}", env_path.display());
    let access_code = parse_dotenv(&env_path);
    println!("cargo:rustc-env=ACCESS_CODE={access_code}");

    // Optional compile-time admin token for `scripts/dev.sh ota` (process env wins over .env).
    println!("cargo:rerun-if-env-changed=OTA_TOKEN");
    let ota_token = env::var("OTA_TOKEN")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            fs::read_to_string(&env_path)
                .ok()
                .and_then(|c| {
                    c.lines().find_map(|l| {
                        l.trim()
                            .strip_prefix("OTA_TOKEN=")
                            .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
                    })
                })
                .unwrap_or_default()
        });
    println!("cargo:rustc-env=OTA_TOKEN={ota_token}");

    // 2. Embed built web app from keybox-winch/web/dist
    let dist_dir = repo_root.join("web").join("dist");
    println!("cargo:rerun-if-changed={}", dist_dir.display());
    if !dist_dir.join("index.html").exists() {
        panic!(
            "Built web app not found at {}. Run `vp build` in `keybox-winch/web` first.",
            dist_dir.display()
        );
    }

    let mut files = Vec::new();
    collect_dist_files(&dist_dir, &dist_dir, &mut files);
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    // The Rive runtime alone is ~1 MB; gzip everything worth it so the page fits an OTA slot.
    // Assets are served with `Content-Encoding: gzip` (flag in the tuple); every browser accepts it.
    let gz_dir = out_dir.join("web_gz");
    fs::create_dir_all(&gz_dir).expect("Failed to create gzip output dir");
    let mut generated = String::from("pub static WEB_ASSETS: &[(&str, &str, bool, &[u8])] = &[\n");
    for (i, (url_path, fs_path)) in files.iter().enumerate() {
        println!("cargo:rerun-if-changed={}", fs_path.display());
        let mime = content_type_for(url_path);
        let raw = fs::read(fs_path).expect("Failed to read web asset");
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        enc.write_all(&raw).expect("gzip failed");
        let zipped = enc.finish().expect("gzip failed");
        let (gzip, abs) = if zipped.len() + 64 < raw.len() {
            let gz_path = gz_dir.join(format!("{i}.gz"));
            fs::write(&gz_path, &zipped).expect("Failed to write gzip asset");
            (true, gz_path.to_string_lossy().replace('\\', "/"))
        } else {
            (false, fs_path.to_string_lossy().replace('\\', "/"))
        };
        generated.push_str(&format!(
            "    ({url_path:?}, {mime:?}, {gzip}, include_bytes!({abs:?})),\n"
        ));
    }
    generated.push_str("];\n");

    fs::write(out_dir.join("web_assets.rs"), generated)
        .expect("Failed to write generated web_assets.rs");
}
