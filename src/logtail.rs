use std::fs::{File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::config;

/// Events extracted from PoE2's Client.txt. Area IDs are normalized to lowercase.
#[derive(Debug, Clone)]
pub enum LogEvent {
    /// `Generating level N area "G1_12" with seed S`
    Area {
        id: String,
        area_level: u32,
        initial: bool,
    },
    /// Login / disconnect markers.
    Login,
    /// `CharName is now level N (Class)`
    Level {
        level: u32,
        class: String,
        character: String,
    },
    /// `set.source.[Name]` display name for the current zone.
    AreaName(String),
}

pub fn spawn(tx: Sender<crate::model::Event>) {
    std::thread::Builder::new()
        .name("log-tail".into())
        .spawn(move || run(tx))
        .expect("spawn log tail");
}

fn run(tx: Sender<crate::model::Event>) {
    let mut tail: Option<Tail> = None;
    loop {
        if tail.is_none() {
            match Tail::open() {
                Ok(mut t) => {
                    // Backfill: replay the tail of the file to establish state without
                    // letting historical areas drive guide advancement.
                    let events = t.backfill();
                    for ev in events {
                        let _ = tx.send(crate::model::Event::Log(ev));
                    }
                    tail = Some(t);
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
            }
        }

        let t = tail.as_mut().unwrap();
        match t.poll() {
            Ok(events) => {
                for ev in events {
                    let _ = tx.send(crate::model::Event::Log(ev));
                }
            }
            Err(_) => tail = None, // file gone / rotated: re-resolve
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

struct Tail {
    path: PathBuf,
    file: File,
    offset: u64,
}

impl Tail {
    fn open() -> anyhow::Result<Self> {
        let path = resolve_path().ok_or_else(|| anyhow::anyhow!("Client.txt not found"))?;
        let mut file = File::open(&path)?;
        let offset = file.metadata()?.len();
        file.seek(SeekFrom::Start(offset))?;
        Ok(Self { path, file, offset })
    }

    /// Parse the last few MB to establish area/level state, then stay at EOF.
    fn backfill(&mut self) -> Vec<LogEvent> {
        let len = self.file.metadata().map(|m| m.len()).unwrap_or(0);
        let start = len.saturating_sub(4 * 1024 * 1024);
        let mut buf = Vec::new();
        if self.file.seek(SeekFrom::Start(start)).is_ok() {
            let _ = self.file.read_to_end(&mut buf);
        }
        let text = String::from_utf8_lossy(&buf);
        let mut out = Vec::new();
        let mut last_area = None;
        let mut last_level = None;
        for line in text.lines() {
            if let Some(ev) = parse_line(line) {
                match &ev {
                    LogEvent::Area { .. } | LogEvent::AreaName(_) => last_area = Some(ev),
                    LogEvent::Level { .. } => last_level = Some(ev),
                    LogEvent::Login => {}
                }
            }
        }
        if let Some(LogEvent::Area { id, area_level, .. }) = last_area {
            out.push(LogEvent::Area {
                id,
                area_level,
                initial: true,
            });
        }
        if let Some(LogEvent::Level {
            level,
            class,
            character,
            ..
        }) = last_level
        {
            out.push(LogEvent::Level {
                level,
                class,
                character,
            });
        }
        // stay at EOF
        let _ = self.file.seek(SeekFrom::Start(len));
        self.offset = len;
        out
    }

    fn poll(&mut self) -> anyhow::Result<Vec<LogEvent>> {
        let meta: Metadata = std::fs::metadata(&self.path)?;
        let len = meta.len();
        if len < self.offset {
            // truncated/rotated: reopen from the start
            let mut file = File::open(&self.path)?;
            file.seek(SeekFrom::Start(0))?;
            self.file = file;
            self.offset = 0;
        }
        if len == self.offset {
            return Ok(Vec::new());
        }
        self.file.seek(SeekFrom::Start(self.offset))?;
        let mut buf = String::new();
        self.file.read_to_string(&mut buf)?;
        self.offset += buf.len() as u64;
        Ok(buf.lines().filter_map(parse_line).collect())
    }
}

fn parse_line(line: &str) -> Option<LogEvent> {
    if let Some(pos) = line.find("Generating level ") {
        let rest = &line[pos + "Generating level ".len()..];
        let area_level: u32 = rest.split_whitespace().next()?.parse().ok()?;
        let quote = rest.find("area \"")?;
        let after = &rest[quote + 6..];
        let end = after.find('"')?;
        let id = after[..end].to_lowercase();
        return Some(LogEvent::Area {
            id,
            area_level,
            initial: false,
        });
    }
    if line.contains(" connected to ") && line.contains(".login.") || line.contains("*****") {
        return Some(LogEvent::Login);
    }
    if let Some(pos) = line.find(" is now level ") {
        let before = line[..pos].rsplit(']').next().unwrap_or("").trim();
        let before = before.trim_start_matches(':').trim();
        let (character, class) = match before.find(" (") {
            Some(p) => (
                before[..p].trim().to_string(),
                before[p + 2..].trim_end_matches(')').trim().to_string(),
            ),
            None => (before.to_string(), String::new()),
        };
        let after = &line[pos + " is now level ".len()..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        let level: u32 = digits.parse().ok()?;
        return Some(LogEvent::Level {
            level,
            class,
            character,
        });
    }
    if let Some(pos) = line.find("set.source.[") {
        let rest = &line[pos + "set.source.[".len()..];
        if let Some(end) = rest.find(']') {
            return Some(LogEvent::AreaName(rest[..end].to_string()));
        }
    }
    None
}

/// Locate `Path of Exile 2/logs/Client.txt` in Steam libraries (Proton) or a custom root.
fn resolve_path() -> Option<PathBuf> {
    if let Some(custom) = config::Config::load().ok().and_then(|c| c.log_path) {
        let p = PathBuf::from(custom);
        if p.exists() {
            return Some(p);
        }
    }
    let home = config::home();
    let mut roots: Vec<PathBuf> = vec![
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];
    // parse library folders so secondary drives (/mnt/games/...) are found
    let vdf = home.join(".steam/steam/steamapps/libraryfolders.vdf");
    if let Ok(text) = std::fs::read_to_string(&vdf) {
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with("\"path\"") {
                if let Some(path) = line.split('"').nth(3) {
                    roots.push(PathBuf::from(path));
                }
            }
        }
    }
    roots.push(PathBuf::from("/mnt/games/SteamLibrary"));
    for root in roots {
        let cand = game_log_in(&root.join("steamapps/common"));
        if let Some(p) = cand {
            return Some(p);
        }
    }
    None
}

fn game_log_in(common: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(common).ok()?;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name == "path of exile 2" {
            let log = entry.path().join("logs/Client.txt");
            if log.exists() {
                return Some(log);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_area_line_case_insensitively() {
        let line = "2026/09/04 20:26:02 6463694 2caa229f [DEBUG Client 320] Generating level 11 area \"G1_12\" with seed 3255708421";
        match parse_line(line) {
            Some(LogEvent::Area { id, area_level, .. }) => {
                assert_eq!(id, "g1_12");
                assert_eq!(area_level, 11);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_level_line() {
        let line = "2026/09/04 20:12:07 5628869 3ef23348 [INFO Client 320] : WokAndWoll (Monk) is now level 11";
        match parse_line(line) {
            Some(LogEvent::Level {
                level,
                class,
                character,
            }) => {
                assert_eq!(level, 11);
                assert_eq!(class, "Monk");
                assert_eq!(character, "WokAndWoll");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_login() {
        let line = "2026/09/04 20:00:00 123 cff [INFO Client 1] : You have been disconnected from the server.";
        assert!(matches!(parse_line(line), None));
        let line = "2026/09/04 20:00:00 123 cff [INFO Client 1] ***** LOG FILE OPENING *****";
        assert!(matches!(parse_line(line), Some(LogEvent::Login)));
    }
}
