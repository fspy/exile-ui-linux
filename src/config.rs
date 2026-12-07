use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Explicit path to the game's Client.txt (Proton/wine installs).
    pub log_path: Option<String>,
    /// Case-insensitive substrings matched against the focused window's class/title.
    pub game_match: Vec<String>,
    pub guide: GuideCfg,
    pub decoder: DecoderCfg,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            log_path: None,
            game_match: vec![
                "pathofexile".into(),
                "path of exile".into(),
                "steam_app_2694490".into(),
            ],
            guide: GuideCfg::default(),
            decoder: DecoderCfg::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GuideCfg {
    pub enabled: bool,
    pub leaguestart: bool,
    pub optionals: bool,
    pub recommend: bool,
    pub timer: bool,
    pub fade: bool,
    pub fade_secs: u64,
    pub font_size: i32,
    pub slot: u32,
}

impl Default for GuideCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            leaguestart: true,
            optionals: true,
            recommend: true,
            timer: true,
            fade: false,
            fade_secs: 10,
            font_size: 14,
            slot: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DecoderCfg {
    pub enabled: bool,
    pub scale: f64,
    /// 1-10, mapped to surface opacity like upstream's TransColor alpha.
    pub transparency: u32,
    /// "vertical" (wrapped grid) or "horizontal" (single row).
    pub alignment: String,
    pub locked: bool,
    /// Dedicated hotkey verb enabled (binds call `decoder-press`).
    pub hotkey: String,
}

impl Default for DecoderCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            scale: 0.7,
            transparency: 10,
            alignment: "vertical".into(),
            locked: false,
            hotkey: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Persisted {
    pub guide_progress: u32,
    pub timer: TimerState,
    pub pos: PosState,
}

impl Default for Persisted {
    fn default() -> Self {
        Self {
            guide_progress: 0,
            timer: TimerState::default(),
            pos: PosState::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerState {
    /// 1-based act index; 8 means epilogue (finished).
    pub current_act: u32,
    pub current_split: u64,
    pub total: u64,
    pub paused: bool,
    /// "date, time" of the run start; empty until a run begins.
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PosState {
    pub guide_x: Option<i32>,
    pub guide_y: Option<i32>,
    pub decoder_x: Option<i32>,
    pub decoder_y: Option<i32>,
    pub decoder_scale: Option<f64>,
    pub decoder_alignment: Option<String>,
    pub decoder_locked: Option<bool>,
}

pub fn config_dir() -> PathBuf {
    if let Some(x) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(x).join("exileui");
    }
    home().join(".config/exileui")
}

pub fn data_dir() -> PathBuf {
    if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(x).join("exileui");
    }
    home().join(".local/share/exileui")
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into()))
}

/// Vendored read-only data shipped in the repository (or installed copy).
pub fn vendored_data_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("EXILEUI_DATA") {
        return PathBuf::from(dir);
    }
    let candidates = [
        // installed layout: ~/.local/bin/exileui -> ~/.local/share/exileui/data
        data_dir().join("data"),
        // next to the binary (portable installs)
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("data")))
            .unwrap_or_default(),
        // dev layout: <repo>/data
        Path::new(env!("CARGO_MANIFEST_DIR")).join("data"),
    ];
    for cand in candidates {
        if cand.join("default-guide-2.json").exists() {
            return cand;
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("data")
}

/// Decoder zone images: user-updated packs take precedence over vendored ones.
pub fn zones_dir() -> PathBuf {
    let user = data_dir().join("zones");
    if user.is_dir() && dir_has_jpgs(&user) {
        user
    } else {
        vendored_data_dir().join("zones")
    }
}

fn dir_has_jpgs(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten().any(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x == "jpg" || x == "png")
            })
        })
        .unwrap_or(false)
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = config_dir().join("config.toml");
        if !path.exists() {
            let cfg = Self::default();
            cfg.save()?;
            return Ok(cfg);
        }
        Ok(toml::from_str(&std::fs::read_to_string(&path)?)?)
    }

    pub fn save(&self) -> Result<()> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("config.toml"), toml::to_string_pretty(self)?)?;
        Ok(())
    }
}

impl Persisted {
    pub fn load() -> Self {
        let path = config_dir().join("state.toml");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(s) = toml::to_string_pretty(self) {
            let _ = std::fs::write(dir.join("state.toml"), s);
        }
    }
}
