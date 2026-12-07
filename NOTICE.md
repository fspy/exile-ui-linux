# Provenance & data attribution

Everything in `data/` is redistributed from
[Lailloken/Exile-UI](https://github.com/Lailloken/Exile-UI) (MIT), the original
Windows/ AutoHotkey project this port is based on:

- `data/default-guide-2.json`, `data/areas-2.json` — campaign guide and area DB
- `data/icons/`, `data/hints/`, `data/ui/` — guide/UI images
- `data/zones/` — act-decoder zone layout pack (upstream `layouts` branch data)
- `data/fonts/Fontin-SmallCaps.ttf` — bundled font

Vendored snapshot: upstream commit `9fe2da26020e78b037664b89aa0c32963ebaa95a`.
`exileui update-layouts` downloads the current pack from the upstream
`layouts_2` branch into `~/.local/share/exileui/zones` at runtime.

All Rust source in `src/` is new code for this port, MIT licensed (see
`LICENSE.md`). This project is not affiliated with or endorsed by Grinding Gear
Games.
