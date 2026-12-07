use std::sync::{Arc, Mutex};

/// Discrete events delivered to the UI thread from background threads / the CLI.
#[derive(Debug, Clone)]
pub enum Event {
    Log(super::logtail::LogEvent),
    Ipc(Ipc),
    /// Game focus state changed (true = game window is the active window).
    Focus(bool),
}

#[derive(Debug, Clone)]
pub enum Ipc {
    TabPress,
    TabRelease,
    DecoderPress,
    DecoderRelease,
    DecoderLock,
    DecoderAltPress,
    DecoderAltRelease,
    DecoderSelect(usize),
    DecoderResetZone,
    DecoderAlign,
    DecoderMBtn,
    GuideToggle,
    GuideNext,
    GuidePrev,
    HintsShow,
    HintsHide,
    TimerPause,
    Status,
    Reload,
}

impl Ipc {
    pub fn name(&self) -> &'static str {
        match self {
            Ipc::TabPress => "omni-press",
            Ipc::TabRelease => "omni-release",
            Ipc::DecoderPress => "decoder-press",
            Ipc::DecoderRelease => "decoder-release",
            Ipc::DecoderLock => "decoder-lock",
            Ipc::DecoderAltPress => "decoder-alt-press",
            Ipc::DecoderAltRelease => "decoder-alt-release",
            Ipc::DecoderSelect(_) => "decoder-select",
            Ipc::DecoderResetZone => "decoder-reset-zone",
            Ipc::DecoderAlign => "decoder-align",
            Ipc::DecoderMBtn => "decoder-mbutton",
            Ipc::GuideToggle => "guide-toggle",
            Ipc::GuideNext => "guide-next",
            Ipc::GuidePrev => "guide-prev",
            Ipc::HintsShow => "hints-show",
            Ipc::HintsHide => "hints-hide",
            Ipc::TimerPause => "timer-pause",
            Ipc::Status => "status",
            Ipc::Reload => "reload-config",
        }
    }

    pub fn from_verb(verb: &str, arg: Option<&str>) -> Option<Ipc> {
        Some(match verb {
            "tab-press" | "omni-press" => Ipc::TabPress,
            "tab-release" | "omni-release" => Ipc::TabRelease,
            "decoder-press" => Ipc::DecoderPress,
            "decoder-release" => Ipc::DecoderRelease,
            "decoder-lock" => Ipc::DecoderLock,
            "decoder-alt-press" => Ipc::DecoderAltPress,
            "decoder-alt-release" => Ipc::DecoderAltRelease,
            "decoder-select" => Ipc::DecoderSelect(arg?.parse().ok()?),
            "decoder-reset-zone" => Ipc::DecoderResetZone,
            "decoder-align" => Ipc::DecoderAlign,
            "decoder-mbutton" => Ipc::DecoderMBtn,
            "guide-toggle" => Ipc::GuideToggle,
            "guide-next" => Ipc::GuideNext,
            "guide-prev" => Ipc::GuidePrev,
            "hints-show" => Ipc::HintsShow,
            "hints-hide" => Ipc::HintsHide,
            "timer-pause" => Ipc::TimerPause,
            "status" => Ipc::Status,
            "reload-config" => Ipc::Reload,
            _ => return None,
        })
    }
}

/// State shared with background threads (they only read/write these fields).
#[derive(Default)]
pub struct Shared {
    pub cursor: (i32, i32),
    pub game_focused: bool,
    pub last_window: String,
    /// Focused monitor geometry (x, y, w, h), refreshed from Hyprland.
    pub monitor: Option<(i32, i32, i32, i32)>,
    /// One-line snapshot for `exileui status`, refreshed by the UI thread.
    pub status: String,
}

pub type SharedState = Arc<Mutex<Shared>>;
