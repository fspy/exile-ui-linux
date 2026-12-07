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

Hyprland's config is Lua (`hl.*`) — copy the ready-made snippet and require it:

```bash
cp contrib/exileui.lua ~/.config/hypr/exileui.lua
```

```lua
-- ~/.config/hypr/hyprland.lua
require("exileui")
```

The snippet autostarts the daemon and wires the binds:

```lua
hl.on("hyprland.start", function()
	hl.exec_cmd("exileui")
end)

-- omni-key: hold >=200ms → decoder layouts (in town) + guide hints.
-- non_consuming = the old `bindn` flag: the key still reaches the game.
hl.bind("Tab", hl.dsp.exec_cmd("exileui tab-press"), { non_consuming = true })
hl.bind("Tab", hl.dsp.exec_cmd("exileui tab-release"), { release = true, non_consuming = true })

-- dedicated decoder key (tap = passthrough, hold >=250ms = overlay)
hl.bind("ALT + E", hl.dsp.exec_cmd("exileui decoder-press"), { non_consuming = true })
hl.bind("ALT + E", hl.dsp.exec_cmd("exileui decoder-release"), { release = true, non_consuming = true })

-- locked mode: toggle while editing / hold-to-hide while locked
hl.bind("SUPER + SHIFT + L", hl.dsp.exec_cmd("exileui decoder-alt-press"), { non_consuming = true })
hl.bind("SUPER + SHIFT + L", hl.dsp.exec_cmd("exileui decoder-alt-release"), { release = true, non_consuming = true })

hl.bind("SUPER + G", hl.dsp.exec_cmd("exileui guide-toggle"))
hl.bind("F3", hl.dsp.exec_cmd("exileui guide-prev"), { non_consuming = true })
hl.bind("F4", hl.dsp.exec_cmd("exileui guide-next"), { non_consuming = true })
hl.bind("SUPER + SHIFT + P", hl.dsp.exec_cmd("exileui timer-pause"))

for i = 1, 7 do
	hl.bind(tostring(i), hl.dsp.exec_cmd("exileui decoder-select " .. i), { non_consuming = true })
end
```

Notes:

- `non_consuming`/`release` are the Lua equivalents of AHK's `~` passthrough and
  the press/release pairing the hold detection needs.
- `Alt_L` (hold-Alt upstream parity) is supported but commented out in the snippet:
  binding a modkey-only keysym can interfere with your existing `ALT + …` binds.
- `SUPER+P` is already `window.pseudo()` in the default config, so timer-pause uses
  `SUPER+SHIFT+P`.
- All commands are ignored unless the game window is focused, so the binds are safe
  to keep global.
- Full snippet: `contrib/exileui.lua` (syntax-checked with `luac -p`).

## Commands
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
