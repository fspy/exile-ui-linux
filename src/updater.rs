use std::io::{Cursor, Read, Write};
use std::path::Path;

use anyhow::{Context, Result};

const VERSION_URL: &str =
    "https://raw.githubusercontent.com/Lailloken/Exile-UI/refs/heads/layouts_2/version%202.json";
const ZIP_URL: &str = "https://github.com/Lailloken/Exile-UI/archive/refs/heads/layouts_2.zip";

fn http_get(url: &str) -> Result<Vec<u8>> {
    let mut resp = ureq::get(url)
        .call()
        .with_context(|| format!("GET {url}"))?;
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .read_to_end(&mut buf)
        .context("read body")?;
    Ok(buf)
}

fn local_version(zones_dir: &Path) -> u32 {
    for name in ["version 2.json", "version.json"] {
        let p = zones_dir.join(name);
        if let Ok(text) = std::fs::read_to_string(p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(v) = v["version"].as_u64() {
                    return v as u32;
                }
            }
        }
    }
    0
}

/// Check the remote layout-pack version. Returns (remote, local).
pub fn check(zones_dir: &Path) -> Result<(u32, u32)> {
    let body = http_get(VERSION_URL)?;
    let remote: serde_json::Value = serde_json::from_slice(&body)?;
    let remote = remote["version"].as_u64().unwrap_or(0) as u32;
    Ok((remote, local_version(zones_dir)))
}

/// Download the layout-pack branch zip and install the `zones 2` files into `data_dir()`.
pub fn update(force: bool) -> Result<String> {
    let user_dir = crate::config::data_dir().join("zones");
    let (remote, local) = check(&user_dir)?;
    if !force && remote <= local {
        return Ok(format!(
            "layout packs up to date (version {local}, remote {remote})"
        ));
    }
    eprintln!("downloading layout packs (remote version {remote})…");
    let zip_bytes = http_get(ZIP_URL)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes))?;
    std::fs::create_dir_all(&user_dir)?;
    let mut installed = 0usize;
    let mut version_written = false;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().unwrap_or_default().to_string();
        let Some(pos) = name.find("act-decoder/zones 2/") else {
            continue;
        };
        let file_name = &name[pos + "act-decoder/zones 2/".len()..];
        if file_name.is_empty() || file_name.contains('/') {
            continue;
        }
        let target = user_dir.join(file_name);
        let mut out = std::fs::File::create(&target)?;
        std::io::copy(&mut entry, &mut out)?;
        installed += 1;
        if file_name.starts_with("version") {
            version_written = true;
        }
    }
    if !version_written {
        // write the checked remote version so subsequent checks short-circuit
        let mut f = std::fs::File::create(user_dir.join("version 2.json"))?;
        writeln!(f, "{{\"version\": {remote}}}")?;
    }
    Ok(format!(
        "installed {installed} layout files into {} (version {remote})",
        user_dir.display()
    ))
}
