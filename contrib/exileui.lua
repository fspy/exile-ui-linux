-- exileui — PoE2 act-tracker + act-decoder overlay binds (Hyprland Lua config).
--
-- Install: copy this file to ~/.config/hypr/exileui.lua and add
--   require("exileui")
-- to ~/.config/hypr/hyprland.lua (after the other requires).
--
-- All commands are no-ops unless the game window is focused, so the binds are
-- safe to keep global. The `non_consuming` option is the Lua equivalent of the
-- old `bindn` flag: the key still reaches the focused window (the game), which
-- is what makes Tab / digits / Alt behave like they did under AHK.

-- ── autostart the daemon with the session ────────────────────────────────────
hl.on("hyprland.start", function()
	hl.exec_cmd("exileui")
end)

-- ── omni-key: hold >=200 ms → decoder layouts (in town) + guide hints ────────
hl.bind("Tab", hl.dsp.exec_cmd("exileui tab-press"), { non_consuming = true })
hl.bind("Tab", hl.dsp.exec_cmd("exileui tab-release"), { release = true, non_consuming = true })

-- ── dedicated decoder key: tap passes through, hold >=250 ms opens ───────────
hl.bind("ALT + E", hl.dsp.exec_cmd("exileui decoder-press"), { non_consuming = true })
hl.bind("ALT + E", hl.dsp.exec_cmd("exileui decoder-release"), { release = true, non_consuming = true })

-- ── locked-mode lock / hold-to-hide ──────────────────────────────────────────
-- Upstream parity is "hold Alt", but binding a modkey-only keysym (Alt_L) can
-- interact with your existing ALT+… binds; use this instead. While editing the
-- decoder it toggles the locked overlay; while locked, holding it hides.
hl.bind("SUPER + SHIFT + L", hl.dsp.exec_cmd("exileui decoder-alt-press"), { non_consuming = true })
hl.bind("SUPER + SHIFT + L", hl.dsp.exec_cmd("exileui decoder-alt-release"), { release = true, non_consuming = true })

-- If you want the original hold-Alt behavior and don't mind the caveat, swap
-- the two binds above for these:
-- hl.bind("Alt_L", hl.dsp.exec_cmd("exileui decoder-alt-press"), { non_consuming = true })
-- hl.bind("Alt_L", hl.dsp.exec_cmd("exileui decoder-alt-release"), { release = true, non_consuming = true })

-- ── guide panel ──────────────────────────────────────────────────────────────
hl.bind("SUPER + G", hl.dsp.exec_cmd("exileui guide-toggle"))
-- non-consuming: F3/F4 keep working in other apps and in the game
hl.bind("F3", hl.dsp.exec_cmd("exileui guide-prev"), { non_consuming = true })
hl.bind("F4", hl.dsp.exec_cmd("exileui guide-next"), { non_consuming = true })
-- (SUPER+P is already window.pseudo() in the default config — use SHIFT+P)
hl.bind("SUPER + SHIFT + P", hl.dsp.exec_cmd("exileui timer-pause"))

-- ── layout variant selection while the decoder is open ───────────────────────
-- non-consuming: the game still receives 1-7 for skill slots.
for i = 1, 7 do
	hl.bind(tostring(i), hl.dsp.exec_cmd("exileui decoder-select " .. i), { non_consuming = true })
end

-- ── arrangement / reset ──────────────────────────────────────────────────────
hl.bind("SUPER + SHIFT + D", hl.dsp.exec_cmd("exileui decoder-align"))
hl.bind("SUPER + SHIFT + R", hl.dsp.exec_cmd("exileui decoder-reset-zone"))
