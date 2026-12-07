# Exile-UI (Linux port): Act-Tracker + Act-Decoder for Hyprland/Wayland

A native Wayland port of the **Act-Tracker** (core guide overlay) and **Act-Decoder**
(zone layout overlay) features from [Lailloken's Exile-UI](https://github.com/Lailloken/Exile-UI),
built for **Path of Exile 2** running under Proton, with overlay surfaces on **Hyprland**
via `wlr-layer-shell`.

No OCR, no screen scraping, no input injection: everything is driven by the game's
`Client.txt` log plus Hyprland IPC (focus + cursor position).

## Features

- **Act-Decoder**: hold a key in town to show zone layout images for the current area,
  with per-image rotate/flip/revert, sub-layout drill-down, variant exclusion,
  vertical/horizontal layouts, wheel resizing, drag positioning, and a locked
  semi-transparent click-through mode that follows you across zones.
- **Act-Tracker (core)**: campaign guide overlay that advances automatically when you
  enter the guide's target area (via the client log), with manual prev/next overrides,
  league-start/twinkrun/optional line filtering, inline icons and colors,
  level recommendations, exp-penalty display, a run timer with per-act splits + CSV
  export, hint popups on key-hold, and hover-reveal/fade behavior.
- **Auto character tracking** from level-up log lines (level, class, character name).
- Layout-pack updater that pulls the upstream `layouts_2` pack from GitHub.

Not ported (out of scope): PoB import (tree/gem overlays), gear tracker, guide editor,
screencap menu, settings GUI (config is TOML), translations, PoE 1.

## Build & install

Requirements (Arch): `gtk4`, `gtk4-layer-shell`, plus the GTK build deps for cargo.

```bash
sudo pacman -S gtk4 gtk4-layer-shell pkg-config
./install.sh
```

`install.sh` builds a release binary, installs it to `~/.local/bin/exileui`, and copies
the vendored data (guide, icons, zone layouts, font) to `~/.local/share/exileui`.

<details>
<summary>Without root (gtk4-layer-shell built into ~/.local)</summary>

```bash
git clone --depth 1 --branch v1.3.0 https://github.com/wmww/gtk4-layer-shell
cd gtk4-layer-shell && meson setup build --prefix="$HOME/.local" && ninja -C build install
cd .. && PKG_CONFIG_PATH=$HOME/.local/lib/pkgconfig cargo build --release
LD_LIBRARY_PATH=$HOME/.local/lib ./target/release/exileui
```
</details>

## Hyprland setup

Add to `hyprland.conf` and autostart the daemon:

```conf
exec-once = exileui

# omni-key: hold >=200ms → decoder layouts (in town) + guide hints
bindn = , Tab, exec, exileui tab-press
bindr = , Tab, exec, exileui tab-release

# dedicated decoder key (optional; only active when the zone has layouts)
bindn = ALT, E, exec, exileui decoder-press
bindr = ALT, E, exec, exileui decoder-release

# hold Alt: toggle the locked overlay (while editing) / temporarily hide it (when locked)
bindn = , ALT_L, exec, exileui decoder-alt-press
bindr = , ALT_L, exec, exileui decoder-alt-release

# guide controls
bind = SUPER, G, exec, exileui guide-toggle
bind = , F3, exec, exileui guide-prev
bind = , F4, exec, exileui guide-next
bind = SUPER, P, exec, exileui timer-pause

# pick layout variant N while the decoder is open (non-consuming: the game still gets 1-8)
bindn = , 1, exec, exileui decoder-select 1
bindn = , 2, exec, exileui decoder-select 2
bindn = , 3, exec, exileui decoder-select 3
```

This is also in `contrib/hyprland-binds.conf`. All commands are ignored unless the
game window is focused, so the binds are safe globally.

## Commands

```
exileui                       start the daemon (no arguments)
exileui status                area/act/level/character/timer/focus/layouts snapshot
exileui tab-press|tab-release omni-key hold handling
exileui decoder-press|release dedicated decoder hotkey hold handling
exileui decoder-lock          toggle locked click-through overlay
exileui decoder-alt-press|release  Alt behavior (lock in edit mode / hide when locked)
exileui decoder-select <n>    choose layout variant n while open
exileui decoder-reset-zone    clear customizations for the current area
exileui decoder-align         toggle vertical/horizontal arrangement
exileui decoder-mbutton       toggle the explanation image
exileui guide-toggle|next|prev
exileui timer-pause
exileui update-layouts [--force]   download the latest layout pack from GitHub
exileui check-layouts         local vs remote layout pack version
```

## Configuration

`~/.config/exileui/config.toml` (created on first run):

```toml
log_path = "/path/to/Path of Exile 2/logs/Client.txt"   # optional override
game_match = ["pathofexile", "path of exile", "steam_app_2694490"]

[guide]
enabled = true
leaguestart = true   # include leaguestart lines / condition pages
optionals = true     # include optional: lines
recommend = true     # show area level recommendations
timer = true
fade = false         # fade the panel in non-town areas after `fade_secs`
fade_secs = 10
font_size = 14
slot = 1

[decoder]
enabled = true
scale = 0.7
transparency = 10    # 1-10, locked-mode opacity
alignment = "vertical"  # or "horizontal"
locked = false
hotkey = ""          # non-empty = dedicated hotkey instead of omni-key outside town
```

Progress, timer and overlay positions live in `~/.config/exileui/state.toml`.

### Log file discovery

Client.txt is found automatically by scanning Steam libraries from
`libraryfolders.vdf` for `steamapps/common/Path of Exile 2/logs/Client.txt`.
For standalone/other wine prefixes set `log_path`.

Tuning tip: `exileui status` prints `window=<class>,<title>` of the focused window.
If the game is not detected as focused, put the relevant substring in `game_match`.

### Layout packs

Zone images ship with the repo (13 MB, upstream snapshot). `exileui update-layouts`
downloads the latest pack from the upstream `layouts_2` branch into
`~/.local/share/exileui/zones` (takes precedence over the vendored copy).

## How it works

- `src/logtail.rs` — tails Client.txt (inotify-free polling, 250 ms), parses
  `Generating level N area "G1_12" with seed S`, level-up lines, login markers.
- `src/hypr.rs` — Hyprland IPC: `activewindow` events for focus gating, `cursorpos`
  polling for hover/fade, `j/monitors` for the game's monitor.
- `src/guide.rs` — guide JSON model, mini-markup renderer (`(img:)`, `(color:)`,
  `(quest:)`, `areaid` translation), condition/run-type filtering, auto-advance,
  exp-penalty formula, timer.
- `src/decoder.rs` — zone image index (`{areaid} {variant}_{sub}.jpg`), sub-layout
  drill-down, exclusion, rotate/flip state.
- `src/ui.rs` — GTK4 layer-shell surfaces: content panels are click-through by
  `wl_surface.set_input_region`; only the guide's control row is interactive.
- `src/ipc.rs` — Unix socket at `$XDG_RUNTIME_DIR/exileui-<uid>.sock`; the CLI verbs
  above are what Hyprland binds call.

## Credits & license

- Data, guide, icons and zone layouts are from
  [Lailloken/Exile-UI](https://github.com/Lailloken/Exile-UI) (MIT).
- This port: MIT (see `LICENSE.md`). Not affiliated with or endorsed by Grinding Gear
  Games. Use at your own risk; follow GGG's third-party tool policy.
