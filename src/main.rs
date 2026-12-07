mod config;
mod decoder;
mod guide;
mod hypr;
mod ipc;
mod logtail;
mod model;
mod ui;
mod updater;

use std::sync::{Arc, Mutex};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => daemon(),
        Some("update-layouts") => {
            let force = args.iter().any(|a| a == "--force");
            println!("{}", updater::update(force)?);
            Ok(())
        }
        Some("check-layouts") => {
            let (remote, local) = updater::check(&config::data_dir().join("zones"))?;
            println!("remote={remote} local={local}");
            Ok(())
        }
        Some("version" | "--version" | "-V") => {
            println!("exileui {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("help" | "--help" | "-h") => {
            print_help();
            Ok(())
        }
        Some(verb) => {
            let resp = ipc::send(verb, args.get(1).map(String::as_str))?;
            println!("{resp}");
            Ok(())
        }
    }
}

fn daemon() -> anyhow::Result<()> {
    let listener = ipc::bind().map_err(|e| {
        anyhow::anyhow!("{e}\n(hint: is the daemon already running? check `exileui status`)")
    })?;
    let cfg = config::Config::load()?;
    let persisted = config::Persisted::load();

    let (tx, rx) = std::sync::mpsc::channel();
    let shared = Arc::new(Mutex::new(model::Shared::default()));

    ipc::spawn_server(listener, tx.clone(), shared.clone());
    logtail::spawn(tx.clone());
    hypr::spawn(tx.clone(), shared.clone(), cfg.game_match.clone());

    ui::run(cfg, persisted, shared, rx)
}

fn print_help() {
    println!(
        r#"exileui {} — PoE2 act-tracker + act-decoder overlay for Hyprland/Wayland

run without arguments to start the daemon.

commands (wire these into hyprland.conf with binds):
  tab-press / tab-release        omni-key: hold >=200ms opens decoder layouts (town) + hints
  decoder-press/release          dedicated decoder hotkey: hold >=250ms opens the layouts
  decoder-lock                   toggle the locked (semi-transparent, click-through) overlay
  decoder-hide-press/release     temporarily hide the locked overlay (Alt held)
  decoder-select <n>             pick layout variant n while the overlay is open
  decoder-reset-zone             reset all customizations for the current area
  decoder-align                  toggle vertical/horizontal arrangement
  decoder-mbutton                toggle the explanation image
  guide-toggle                   show/hide the guide panel
  guide-next / guide-prev        advance/revert a guide page (manual override)
  timer-pause                    pause/resume the run timer
  status                         print current area/act/level/character/timer
  update-layouts [--force]       download the latest layout pack from github
  check-layouts                  show local vs remote layout pack version
  version | help

config:  ~/.config/exileui/config.toml
state:   ~/.config/exileui/state.toml
"#,
        env!("CARGO_PKG_VERSION")
    );
}
