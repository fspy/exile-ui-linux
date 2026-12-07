-- exileui — PoE2 act-tracker + act-decoder overlay binds (Hyprland Lua config).
--
-- Install: copy this file to ~/.config/hypr/exileui.lua and add
--   require("exileui")
-- to ~/.config/hypr/hyprland.lua (after the other requires).
--
-- Trigger design:
--   * The omni-gesture (hold to show layouts + hints) is on the MIDDLE MOUSE
--     button — it doesn't fight with the game's own Tab/Alt handling.
--   * While held, a submap makes 1-7 select layout variants (and the keys are
--     still passed through to the game).
--   * Mouse release binds must use `release = true` WITHOUT `mouse = true`
--     (the Lua API rejects that combination: "mouse is exclusive").

-- ── omni gesture: hold middle mouse → decoder layouts + guide hints ──────────
hl.bind("mouse:274", function()
	hl.dispatch(hl.dsp.submap("exileui"))
	hl.dispatch(hl.dsp.exec_cmd("exileui omni-press"))
end, { non_consuming = true, submap_universal = true })

hl.bind("mouse:274", function()
	hl.dispatch(hl.dsp.exec_cmd("exileui omni-release"))
	hl.dispatch(hl.dsp.submap("reset"))
end, { release = true, non_consuming = true, submap_universal = true })

-- Active while the omni gesture is held: pick a layout variant, or abort.
hl.define_submap("exileui", function()
	for i = 1, 8 do
		hl.bind(tostring(i), hl.dsp.exec_cmd("exileui decoder-select " .. i), { non_consuming = true })
	end
	-- Q: back to the top level for this area (upstream parity)
	hl.bind("q", hl.dsp.exec_cmd("exileui decoder-reset-zone"), { non_consuming = true })
	-- hold Alt while holding the gesture: toggle the locked (persistent) overlay,
	-- so it stays up after the mouse button is released. Scoped to this submap so
	-- Alt is untouched everywhere else.
	hl.bind("Alt_L", hl.dsp.exec_cmd("exileui decoder-alt-press"), { non_consuming = true })
	hl.bind("Alt_L", hl.dsp.exec_cmd("exileui decoder-alt-release"), { release = true, non_consuming = true })
	hl.bind("Escape", function()
		hl.dispatch(hl.dsp.exec_cmd("exileui decoder-reset-zone"))
		hl.dispatch(hl.dsp.exec_cmd("exileui omni-release"))
		hl.dispatch(hl.dsp.submap("reset"))
	end, { non_consuming = true })
end)

-- ── dedicated decoder key (hold >=250 ms; tap passes through) ───────────────
hl.bind("ALT + E", hl.dsp.exec_cmd("exileui decoder-press"), { non_consuming = true, submap_universal = true })
hl.bind("ALT + E", hl.dsp.exec_cmd("exileui decoder-release"), { release = true, non_consuming = true, submap_universal = true })

-- ── locked-mode lock / hold-to-hide ─────────────────────────────────────────
-- While editing: toggles the locked overlay. While locked: holding it hides.
hl.bind("SUPER + SHIFT + L", hl.dsp.exec_cmd("exileui decoder-alt-press"), { non_consuming = true, submap_universal = true })
hl.bind("SUPER + SHIFT + L", hl.dsp.exec_cmd("exileui decoder-alt-release"), { release = true, non_consuming = true, submap_universal = true })

-- ── guide panel ──────────────────────────────────────────────────────────────
hl.bind("SUPER + G", hl.dsp.exec_cmd("exileui guide-toggle"), { submap_universal = true })
hl.bind("F3", hl.dsp.exec_cmd("exileui guide-prev"), { non_consuming = true, submap_universal = true })
hl.bind("F4", hl.dsp.exec_cmd("exileui guide-next"), { non_consuming = true, submap_universal = true })
-- (SUPER+P is already window.pseudo() in the default config — use SHIFT+P)
hl.bind("SUPER + SHIFT + P", hl.dsp.exec_cmd("exileui timer-pause"), { submap_universal = true })

-- ── arrangement / reset ──────────────────────────────────────────────────────
hl.bind("SUPER + SHIFT + D", hl.dsp.exec_cmd("exileui decoder-align"), { submap_universal = true })
hl.bind("SUPER + SHIFT + R", hl.dsp.exec_cmd("exileui decoder-reset-zone"), { submap_universal = true })

-- Prefer a side mouse button? Swap in mouse:275 (back) / mouse:276 (forward),
-- e.g. if middle mouse is a skill in your build.
