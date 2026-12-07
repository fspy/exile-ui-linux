use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::model::{Event, SharedState};

fn runtime_dir() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    base.join("hypr")
}

fn instance_dir() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let dir = runtime_dir().join(sig);
    dir.is_dir().then_some(dir)
}

/// One-shot request on Hyprland's command socket (`socket.sock`).
pub fn query(cmd: &str) -> Option<String> {
    let dir = instance_dir()?;
    let mut s = UnixStream::connect(dir.join(".socket.sock")).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    s.shutdown(std::net::Shutdown::Write).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

fn is_game(class_title: &str, patterns: &[String]) -> bool {
    let low = class_title.to_lowercase();
    patterns.iter().any(|p| low.contains(&p.to_lowercase()))
}

/// Geometry (x, y, w, h) of the currently focused monitor.
pub fn focused_monitor_geometry() -> Option<(i32, i32, i32, i32)> {
    let json = query("j/monitors")?;
    let v: serde_json::Value = serde_json::from_str(&json).ok()?;
    let arr = v.as_array()?;
    let m = arr
        .iter()
        .find(|m| m["focused"].as_bool().unwrap_or(false))?;
    Some((
        m["x"].as_i64()? as i32,
        m["y"].as_i64()? as i32,
        m["width"].as_i64()? as i32,
        m["height"].as_i64()? as i32,
    ))
}

fn refresh_monitor(shared: &SharedState) {
    if let Some(geo) = focused_monitor_geometry() {
        if let Ok(mut s) = shared.lock() {
            s.monitor = Some(geo);
        }
    }
}

pub fn spawn(tx: Sender<Event>, shared: SharedState, patterns: Vec<String>) {
    spawn_events(tx.clone(), shared.clone(), patterns.clone());
    spawn_cursor(tx, shared, patterns);
}

fn spawn_events(tx: Sender<Event>, shared: SharedState, patterns: Vec<String>) {
    std::thread::Builder::new()
        .name("hypr-events".into())
        .spawn(move || {
            refresh_monitor(&shared);
            // initial focus state
            if let Some(json) = query("j/activewindow") {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) {
                    let class = v["class"].as_str().unwrap_or("");
                    let title = v["title"].as_str().unwrap_or("");
                    let line = format!("{class},{title}");
                    let focused = is_game(&line, &patterns);
                    if let Ok(mut s) = shared.lock() {
                        s.game_focused = focused;
                        s.last_window = line;
                    }
                    let _ = tx.send(Event::Focus(focused));
                }
            }
            loop {
                let Some(dir) = instance_dir() else {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                };
                let Ok(stream) = UnixStream::connect(dir.join(".socket2.sock")) else {
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                };
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(Result::ok) {
                    if let Some(payload) = line.strip_prefix("activewindow>>") {
                        let focused = is_game(payload, &patterns);
                        let changed = shared
                            .lock()
                            .map(|mut s| {
                                let changed = s.game_focused != focused;
                                s.game_focused = focused;
                                s.last_window = payload.to_string();
                                changed
                            })
                            .unwrap_or(false);
                        if changed {
                            if focused {
                                refresh_monitor(&shared);
                            }
                            let _ = tx.send(Event::Focus(focused));
                        }
                    }
                }
                std::thread::sleep(Duration::from_secs(1)); // socket died: reconnect
            }
        })
        .expect("spawn hypr events");
}

fn spawn_cursor(_tx: Sender<Event>, shared: SharedState, _patterns: Vec<String>) {
    std::thread::Builder::new()
        .name("hypr-cursor".into())
        .spawn(move || {
            let mut last = (-1, -1);
            loop {
                if let Some(pos) = query("cursorpos").and_then(|s| parse_cursor(&s)) {
                    if pos != last {
                        last = pos;
                        if let Ok(mut s) = shared.lock() {
                            s.cursor = pos;
                        }

                    }
                }
                std::thread::sleep(Duration::from_millis(40));
            }
        })
        .expect("spawn hypr cursor");
}

fn parse_cursor(s: &str) -> Option<(i32, i32)> {
    let mut it = s.trim().split(',');
    let x = it.next()?.trim().parse().ok()?;
    let y = it.next()?.trim().parse().ok()?;
    Some((x, y))
}
