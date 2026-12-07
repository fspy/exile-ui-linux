use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use gtk::gdk::prelude::*;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::{self, Config, Persisted};
use crate::decoder::{Decoder, ZoneIndex};
use crate::guide::{self, Areas, Guide, SegKind};
use crate::logtail::LogEvent;
use crate::model::{Event, Ipc, SharedState};

pub fn run(
    cfg: Config,
    persisted: Persisted,
    shared: SharedState,
    rx: Receiver<Event>,
) -> anyhow::Result<()> {
    install_font();
    let app = gtk::Application::builder()
        .application_id("dev.exileui.overlay")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let rx = Rc::new(RefCell::new(Some(rx)));
    app.connect_activate(move |app| {
        let Some(rx) = rx.borrow_mut().take() else {
            return;
        };
        let data = config::vendored_data_dir();
        let zones = ZoneIndex::load(&config::zones_dir());
        let areas = Areas::load(&data.join("areas-2.json"))
            .map_err(|e| eprintln!("failed to load area DB: {e:?}"))
            .unwrap_or_default();
        let guide = Guide::load(&data.join("default-guide-2.json"), persisted.guide_progress)
            .map_err(|e| eprintln!("failed to load guide: {e:?}"))
            .unwrap_or(Guide::empty());

        let ui = Rc::new(RefCell::new(Ui::new(
            app.clone(),
            cfg.clone(),
            persisted.clone(),
            shared.clone(),
            zones,
            areas,
            guide,
        )));
        {
            let mut u = ui.borrow_mut();
            u.weak_self = Rc::downgrade(&ui);
            u.build_windows();
            u.rebuild_guide();
            u.rebuild_decoder();
            u.present_default();
        }
        eprintln!(
            "[exileui] UI built; layer support = {}",
            gtk4_layer_shell::is_supported()
        );
        spawn_tick(ui.clone(), rx);
    });

    app.run();
    Ok(())
}

fn install_font() {
    let src = config::vendored_data_dir().join("fonts/Fontin-SmallCaps.ttf");
    let dir = config::home().join(".local/share/fonts");
    let dst = dir.join("Fontin-SmallCaps.ttf");
    if src.exists() && !dst.exists() {
        let _ = std::fs::create_dir_all(&dir);
        if std::fs::copy(&src, &dst).is_ok() {
            let _ = std::process::Command::new("fc-cache").arg("-f").status();
        }
    }
}

struct Ui {
    cfg: Config,
    persisted: Persisted,
    shared: SharedState,
    zones: ZoneIndex,
    areas: Areas,
    guide: Guide,
    decoder: Decoder,
    weak_self: Weak<RefCell<Ui>>,

    area: String,
    area_name: String,
    act: u32,
    area_level: u32,
    level: u32,
    class: String,
    character: String,
    focused: bool,
    last_area_change: Instant,

    tab_pressed: Option<Instant>,
    tab_opened: bool,
    dec_pressed: Option<Instant>,
    dec_opened: bool,
    decoder_tab: bool,
    decoder_locked: bool,
    decoder_hidden: bool,
    guide_visible: bool,

    guide_pos: (i32, i32),
    decoder_pos: (i32, i32),
    decoder_pos_init: bool,
    decoder_auto: bool,
    dirty_guide: bool,
    dirty_decoder: bool,
    timer_acc: Instant,
    status_acc: Instant,
    save_acc: Instant,
    last_cmd: Option<(Instant, String)>,

    win_guide: gtk::ApplicationWindow,
    guide_root: gtk::Box,
    guide_lines: gtk::Box,
    guide_controls: gtk::Box,
    lbl_reco: gtk::Label,
    lbl_exp: gtk::Label,
    lbl_timer_total: gtk::Label,
    lbl_timer_act: gtk::Label,
    lbl_timer_split: gtk::Label,
    win_decoder: gtk::ApplicationWindow,
    dec_box: gtk::Box,
    win_hints: gtk::ApplicationWindow,
    hints_box: gtk::Box,
}

impl Ui {
    #[allow(clippy::too_many_arguments)]
    fn new(
        app: gtk::Application,
        cfg: Config,
        persisted: Persisted,
        shared: SharedState,
        zones: ZoneIndex,
        areas: Areas,
        guide: Guide,
    ) -> Self {
        let win_guide = layer_window(&app, "exileui-guide");
        let win_decoder = layer_window(&app, "exileui-decoder");
        let win_hints = layer_window(&app, "exileui-hints");
        let decoder_locked = cfg.decoder.locked || persisted.pos.decoder_locked.unwrap_or(false);
        let decoder_auto = persisted.pos.decoder_x.is_none();
        let guide_pos = (
            persisted.pos.guide_x.unwrap_or(48),
            persisted.pos.guide_y.unwrap_or(140),
        );
        Self {
            decoder: Decoder::default(),
            decoder_locked,
            cfg,
            persisted,
            shared,
            zones,
            areas,
            guide,
            weak_self: Weak::new(),
            area: String::new(),
            area_name: String::new(),
            act: 0,
            area_level: 0,
            level: 0,
            class: String::new(),
            character: String::new(),
            focused: false,
            last_area_change: Instant::now(),
            tab_pressed: None,
            tab_opened: false,
            dec_pressed: None,
            dec_opened: false,
            decoder_tab: false,
            decoder_hidden: false,
            guide_visible: true,
            guide_pos,
            decoder_pos: (0, 0),
            decoder_pos_init: false,
            decoder_auto,
            dirty_guide: true,
            dirty_decoder: true,
            timer_acc: Instant::now(),
            status_acc: Instant::now(),
            save_acc: Instant::now(),
            last_cmd: None,
            win_guide,
            guide_root: gtk::Box::new(gtk::Orientation::Vertical, 2),
            guide_lines: gtk::Box::new(gtk::Orientation::Vertical, 1),
            guide_controls: gtk::Box::new(gtk::Orientation::Vertical, 2),
            lbl_reco: gtk::Label::new(None),
            lbl_exp: gtk::Label::new(None),
            lbl_timer_total: gtk::Label::new(None),
            lbl_timer_act: gtk::Label::new(None),
            lbl_timer_split: gtk::Label::new(None),
            win_decoder,
            dec_box: gtk::Box::new(gtk::Orientation::Vertical, 2),
            win_hints,
            hints_box: gtk::Box::new(gtk::Orientation::Vertical, 0),
        }
    }

    fn build_windows(&mut self) {
        let display = gtk::gdk::Display::default().expect("display");
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&css(self.cfg.guide.font_size));
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );

        // ---- guide -------------------------------------------------------
        let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
        content.add_css_class("panel");
        content.set_width_request(380);
        content.append(&self.guide_lines);
        self.guide_root = content.clone();

        let controls = gtk::Box::new(gtk::Orientation::Vertical, 2);
        controls.add_css_class("controls");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        let drag = icon_image("drag.png", 14);
        wire_guide_drag(&drag, &self.weak_self);
        top.append(&drag);
        self.lbl_reco.add_css_class("reco");
        self.lbl_reco.set_xalign(0.0);
        self.lbl_reco.set_hexpand(true);
        top.append(&self.lbl_reco);
        controls.append(&top);

        let btns = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        let prev = flat_button("<");
        let next = flat_button(">");
        btns.append(&prev);
        btns.append(&next);
        self.lbl_exp.add_css_class("exp");
        self.lbl_exp.set_hexpand(false);
        btns.append(&self.lbl_exp);
        let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        btns.append(&spacer);
        for lbl in [
            &self.lbl_timer_total,
            &self.lbl_timer_act,
            &self.lbl_timer_split,
        ] {
            lbl.add_css_class("timer");
            btns.append(lbl);
        }
        controls.append(&btns);
        content.append(&controls);
        self.win_guide.set_child(Some(&content));
        self.guide_controls = controls;

        if let Some(ui) = self.weak_self.upgrade() {
            let ui2 = ui.clone();
            prev.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let ls = u.cfg.guide.leaguestart;
                    u.guide.prev(ls);
                    u.persisted.guide_progress = u.guide.progress as u32;
                    u.dirty_guide = true;
                }
            });
            let ui2 = ui.clone();
            next.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let ls = u.cfg.guide.leaguestart;
                    u.guide.next(ls);
                    u.persisted.guide_progress = u.guide.progress as u32;
                    u.dirty_guide = true;
                }
            });
            let ui2 = ui.clone();
            let pause = gtk::GestureClick::new();
            pause.connect_pressed(move |_, _, _, _| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    u.persisted.timer.paused = !u.persisted.timer.paused;
                    u.dirty_guide = true;
                }
            });
            self.lbl_timer_total.add_controller(pause);
        }

        // ---- decoder ------------------------------------------------------
        let dec_root = gtk::Box::new(gtk::Orientation::Vertical, 2);
        dec_root.add_css_class("panel");
        dec_root.append(&self.dec_box);
        self.win_decoder.set_child(Some(&dec_root));
        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::HORIZONTAL,
        );
        if let Some(ui) = self.weak_self.upgrade() {
            let ui2 = ui.clone();
            scroll.connect_scroll(move |_, _dx, dy| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    if !(u.decoder_tab || u.decoder_locked) {
                        return gtk::glib::Propagation::Proceed;
                    }
                    let s = if dy > 0.0 { -0.1 } else { 0.1 };
                    u.cfg.decoder.scale = (u.cfg.decoder.scale + s).clamp(0.4, 1.5);
                    u.persisted.pos.decoder_scale = Some(u.cfg.decoder.scale);
                    u.dirty_decoder = true;
                }
                gtk::glib::Propagation::Proceed
            });
        }
        self.win_decoder.add_controller(scroll);

        // ---- hints ---------------------------------------------------------
        let hints_root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        hints_root.add_css_class("panel");
        hints_root.append(&self.hints_box);
        self.win_hints.set_child(Some(&hints_root));
    }

    fn present_default(&mut self) {
        self.apply_visibility();
        self.win_hints.set_visible(false);
        apply_pos(&self.win_guide, self.guide_pos.0, self.guide_pos.1);
        apply_pos(&self.win_decoder, 0, 0);
    }

    // -----------------------------------------------------------------------
    fn rebuild_guide(&mut self) {
        self.guide.rebuild(
            self.cfg.guide.leaguestart,
            self.cfg.guide.optionals,
            self.cfg.guide.recommend,
            &self.areas,
            self.act,
        );
        self.persisted.guide_progress = self.guide.progress as u32;
        let reco = self.recommendation_text();
        let exp = guide::exp_percent(self.level, self.area_level, self.in_town_or_hideout());
        let lines = self.guide.lines.clone();
        if std::env::var_os("EXILEUI_DEBUG").is_some() {
            eprintln!(
                "[guide] progress={} target={:?} act={} area={}",
                self.guide.progress, self.guide.target_area, self.act, self.area
            );
            for line in &lines {
                let text: Vec<String> = line
                    .segs
                    .iter()
                    .map(|s| match s.kind {
                        SegKind::Text => s.text.clone(),
                        SegKind::Img => format!("[{}]", s.text),
                    })
                    .collect();
                eprintln!(
                    "[guide]   {}{} {}",
                    if line.bullet { "• " } else { "  " },
                    if line.hint { "~ " } else { "" },
                    text.join(" ")
                );
            }
        }

        while let Some(child) = self.guide_lines.first_child() {
            self.guide_lines.remove(&child);
        }
        for line in &lines {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
            if line.bullet {
                row.append(&icon_image(
                    if line.optional {
                        "bullet_plus.png"
                    } else {
                        "bullet_diamond.png"
                    },
                    10,
                ));
            } else if line.hint {
                let pad = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                pad.set_size_request(10, 1);
                row.append(&pad);
            }
            for seg in &line.segs {
                match seg.kind {
                    SegKind::Text => {
                        let lbl = gtk::Label::new(None);
                        lbl.set_use_markup(true);
                        lbl.set_markup(&markup(&seg.text, seg.color));
                        lbl.set_wrap(true);
                        lbl.set_xalign(0.0);
                        if line.hint {
                            lbl.add_css_class("hint");
                        }
                        row.append(&lbl);
                    }
                    SegKind::Img => {
                        row.append(&icon_image(&format!("{}.png", seg.text), 15));
                    }
                }
            }
            self.guide_lines.append(&row);
        }

        self.lbl_reco.set_text(&reco);
        self.lbl_exp.set_text(&exp);
        if self.cfg.guide.timer {
            let t = &self.persisted.timer;
            self.lbl_timer_total
                .set_text(&guide::format_secs(t.total + t.current_split));
            self.lbl_timer_act
                .set_text(&guide::act_label(t.current_act.max(1)));
            self.lbl_timer_split
                .set_text(&guide::format_secs(t.current_split));
        } else {
            self.lbl_timer_total.set_text("");
            self.lbl_timer_act.set_text("");
            self.lbl_timer_split.set_text("");
        }
        fit_window(&self.win_guide, &self.guide_root, 380);
    }

    fn rebuild_decoder(&mut self) {
        while let Some(child) = self.dec_box.first_child() {
            self.dec_box.remove(&child);
        }
        if self.decoder.loaded.is_empty() && !self.decoder.explanation {
            self.dec_box.append(&label("no layout for this area", 0.5));
            return;
        }
        let scale = self.cfg.decoder.scale;
        let per_row = if self.cfg.decoder.alignment == "horizontal" {
            usize::MAX
        } else {
            3
        };
        let show_chrome = self.decoder_tab;

        let mut items: Vec<(usize, PathBuf, i32, Option<String>)> = self
            .decoder
            .loaded
            .iter()
            .map(|l| (l.index, l.path.clone(), l.rotation, l.flip.clone()))
            .collect();
        if self.decoder.explanation {
            items.push((0, config::zones_dir().join("explanation.jpg"), 0, None));
        }

        if show_chrome {
            self.dec_box.append(&self.decoder_header());
        }
        let (monitor_w, _monitor_h) = self.monitor_size();
        let mut row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        let mut in_row = 0usize;
        for (index, path, rotation, flip) in items {
            if in_row >= per_row {
                self.dec_box.append(&row);
                row = gtk::Box::new(gtk::Orientation::Horizontal, 2);
                in_row = 0;
            }
            in_row += 1;
            let Some(pb) = self.load_transform(&path, rotation, flip.as_deref()) else {
                continue;
            };
            let cols = per_row.min(3) as f64;
            let max_w = (monitor_w as f64 * 0.9 / cols).max(200.0);
            let target_w = ((pb.width() as f64) * scale).min(max_w);
            let target_h = ((pb.height() as f64) * (target_w / pb.width() as f64)).round() as i32;
            let Some(scaled) = pb.scale_simple(
                target_w.round() as i32,
                target_h.max(1),
                gdk_pixbuf::InterpType::Bilinear,
            ) else {
                continue;
            };

            let cell = gtk::Box::new(gtk::Orientation::Vertical, 0);
            if show_chrome && index > 0 {
                cell.append(&self.decoder_chrome(index));
            }
            let pic = gtk::Picture::new();
            pic.set_paintable(Some(&gtk::gdk::Texture::for_pixbuf(&scaled)));
            pic.set_can_shrink(false);
            if show_chrome && index > 0 {
                let click = gtk::GestureClick::new();
                click.set_button(1);
                if let Some(ui) = self.weak_self.upgrade() {
                    let ui2 = ui.clone();
                    click.connect_pressed(move |_, _, _, _| {
                        if let Ok(mut u) = ui2.try_borrow_mut() {
                            let zones = u.zones.clone();
                            u.decoder.select(index, &zones);
                            u.dirty_decoder = true;
                        }
                    });
                }
                pic.add_controller(click);
                let click = gtk::GestureClick::new();
                click.set_button(3);
                if let Some(ui) = self.weak_self.upgrade() {
                    let ui2 = ui.clone();
                    click.connect_pressed(move |_, _, _, _| {
                        if let Ok(mut u) = ui2.try_borrow_mut() {
                            let zones = u.zones.clone();
                            u.decoder.exclude_variant(index, &zones);
                            u.dirty_decoder = true;
                        }
                    });
                }
                pic.add_controller(click);
            }
            cell.append(&pic);
            row.append(&cell);
        }
        self.dec_box.append(&row);
        let root = self
            .win_decoder
            .child()
            .and_then(|c| c.downcast::<gtk::Box>().ok());
        if let Some(root) = root {
            fit_window(&self.win_decoder, &root, 80);
        }
        self.apply_input_regions();
    }

    fn decoder_chrome(&self, index: usize) -> gtk::Box {
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        let num = label(&index.to_string(), 0.0);
        num.add_css_class("num");
        hdr.append(&num);
        let rot = flat_button("⟳");
        let fh = flat_button("⇋");
        let fv = flat_button("⇅");
        let rev = flat_button("↺");
        hdr.append(&rot);
        hdr.append(&fh);
        hdr.append(&fv);
        hdr.append(&rev);
        if let Some(ui) = self.weak_self.upgrade() {
            let ui2 = ui.clone();
            rot.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let zones = u.zones.clone();
                    u.decoder.rotate(index, 90, &zones);
                    u.dirty_decoder = true;
                }
            });
            let ui2 = ui.clone();
            fh.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let zones = u.zones.clone();
                    u.decoder.flip(index, true, &zones);
                    u.dirty_decoder = true;
                }
            });
            let ui2 = ui.clone();
            fv.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let zones = u.zones.clone();
                    u.decoder.flip(index, false, &zones);
                    u.dirty_decoder = true;
                }
            });
            let ui2 = ui.clone();
            rev.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let zones = u.zones.clone();
                    u.decoder.revert(index, &zones);
                    u.dirty_decoder = true;
                }
            });
        }
        hdr
    }

    fn decoder_header(&self) -> gtk::Box {
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        let drag = icon_image("drag.png", 14);
        wire_decoder_drag(&drag, &self.weak_self);
        bar.append(&drag);
        let align = flat_button(if self.cfg.decoder.alignment == "vertical" {
            "⇔"
        } else {
            "⇕"
        });
        let reset_zone = flat_button("⟲");
        let reset_all = flat_button("⟳");
        bar.append(&align);
        bar.append(&reset_zone);
        bar.append(&reset_all);
        let path = self.decoder.subzone.clone().unwrap_or_else(|| "all".into());
        let crumb = label(&format!("{} / {}", self.area, path), 0.0);
        crumb.add_css_class("crumb");
        crumb.set_hexpand(true);
        bar.append(&crumb);
        if let Some(ui) = self.weak_self.upgrade() {
            let ui2 = ui.clone();
            align.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    u.cfg.decoder.alignment = if u.cfg.decoder.alignment == "vertical" {
                        "horizontal".into()
                    } else {
                        "vertical".into()
                    };
                    u.persisted.pos.decoder_alignment = Some(u.cfg.decoder.alignment.clone());
                    u.dirty_decoder = true;
                }
            });
            let ui2 = ui.clone();
            reset_zone.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let zones = u.zones.clone();
                    u.decoder.reset_zone(&zones);
                    u.dirty_decoder = true;
                }
            });
            let ui2 = ui.clone();
            reset_all.connect_clicked(move |_| {
                if let Ok(mut u) = ui2.try_borrow_mut() {
                    let zones = u.zones.clone();
                    u.decoder.reset_zone(&zones);
                    u.dirty_decoder = true;
                }
            });
        }
        bar
    }

    fn load_transform(
        &self,
        path: &PathBuf,
        rotation: i32,
        flip: Option<&str>,
    ) -> Option<gdk_pixbuf::Pixbuf> {
        let mut pb = gdk_pixbuf::Pixbuf::from_file(path).ok()?;
        if let Some(f) = flip {
            pb = if f == "h" {
                pb.flip(true)?
            } else {
                pb.flip(false)?
            };
        }
        let rot = ((rotation % 360) + 360) % 360;
        pb = match rot {
            90 => pb.rotate_simple(gdk_pixbuf::PixbufRotation::Counterclockwise)?,
            180 => pb.rotate_simple(gdk_pixbuf::PixbufRotation::Upsidedown)?,
            270 => pb.rotate_simple(gdk_pixbuf::PixbufRotation::Clockwise)?,
            _ => pb,
        };
        Some(pb)
    }

    // -----------------------------------------------------------------------
    fn apply_input_regions(&mut self) {
        if let Some(rect) = self.guide_controls.compute_bounds(&self.win_guide) {
            if let Some(surface) = self.win_guide.surface() {
                let region =
                    gtk::gdk::cairo::Region::create_rectangle(&gtk::gdk::cairo::RectangleInt::new(
                        rect.x() as i32,
                        rect.y() as i32,
                        rect.width().max(1.0) as i32,
                        rect.height().max(1.0) as i32,
                    ));
                surface.set_input_region(Some(&region));
            }
        }
        let interactive = self.decoder_tab && !self.decoder_hidden;
        if let Some(surface) = self.win_decoder.surface() {
            if interactive {
                surface.set_input_region(None);
            } else {
                surface.set_input_region(Some(&gtk::gdk::cairo::Region::create()));
            }
        }
    }

    fn guide_hovered(&self) -> bool {
        let (cx, cy) = self.shared.lock().map(|s| s.cursor).unwrap_or((0, 0));
        let (x, y) = self.guide_pos;
        let w = self.win_guide.width().max(1);
        let h = self.win_guide.height().max(1);
        cx >= x && cy >= y && cx <= x + w && cy <= y + h
    }

    fn apply_opacity(&self) {
        let faded = self.cfg.guide.fade
            && !self.guide_hovered()
            && !self.in_town_or_hideout()
            && self.last_area_change.elapsed().as_secs() >= self.cfg.guide.fade_secs
            && !self.decoder_tab;
        self.win_guide.set_opacity(if faded { 0.15 } else { 1.0 });

        let dec_opacity = if self.decoder_hidden {
            0.0
        } else if self.decoder_tab {
            1.0
        } else if self.decoder_locked {
            self.cfg.decoder.transparency.clamp(1, 10) as f64 / 10.0
        } else {
            0.0
        };
        self.win_decoder.set_opacity(dec_opacity);
    }

    /// Overlays are only shown while the game is the active window.
    fn apply_visibility(&self) {
        let show = self.focused;
        self.win_guide.set_visible(show && self.guide_visible);
        self.win_decoder
            .set_visible(show && (self.decoder_tab || self.decoder_locked));
        if !show {
            self.win_hints.set_visible(false);
        }
    }

    // -----------------------------------------------------------------------
    fn handle_event(ui: &Rc<RefCell<Ui>>, ev: Event) {
        match ev {
            Event::Focus(f) => {
                if let Ok(mut u) = ui.try_borrow_mut() {
                    u.focused = f;
                    if f {
                        u.apply_monitor();
                        if u.decoder_auto {
                            u.decoder_pos_init = false;
                        }
                    }
                    if !f {
                        u.decoder_tab = false;
                        u.win_hints.set_visible(false);
                        u.apply_input_regions();
                        u.apply_opacity();
                    }
                    u.apply_visibility();
                }
            }
            Event::Log(LogEvent::Area {
                id,
                area_level,
                initial,
            }) => {
                if let Ok(mut u) = ui.try_borrow_mut() {
                    u.area = id.clone();
                    u.area_level = area_level;
                    u.last_area_change = Instant::now();
                    let act = u.areas.act_of(&id);
                    if act > 0 {
                        u.act = act;
                        let t = &mut u.persisted.timer;
                        if t.current_act == 0 {
                            t.current_act = act;
                        } else if act > t.current_act && act <= 8 {
                            t.total += t.current_split;
                            t.current_split = 0;
                            t.current_act = act;
                        }
                    }
                    u.area_name = u.areas.display_name(&id).unwrap_or_default();
                    let zones = u.zones.clone();
                    u.decoder.set_area(&id, &zones);
                    u.decoder.explanation = false;
                    u.dirty_decoder = true;
                    if !initial {
                        let ls = u.cfg.guide.leaguestart;
                        if u.guide.on_area(&id, ls) {
                            u.persisted.guide_progress = u.guide.progress as u32;
                            u.persisted.save();
                        }
                    }
                    u.dirty_guide = true;
                }
            }
            Event::Log(LogEvent::Level {
                level,
                class,
                character,
            }) => {
                if let Ok(mut u) = ui.try_borrow_mut() {
                    u.level = level;
                    if !class.is_empty() {
                        u.class = class;
                    }
                    if !character.is_empty() {
                        u.character = character;
                    }
                    u.dirty_guide = true;
                }
            }
            Event::Log(LogEvent::AreaName(name)) => {
                if let Ok(mut u) = ui.try_borrow_mut() {
                    u.area_name = name;
                }
            }
            Event::Log(LogEvent::Login) => {
                if let Ok(mut u) = ui.try_borrow_mut() {
                    u.persisted.timer.paused = true;
                }
            }
            Event::Ipc(cmd) => Self::handle_ipc(ui, cmd),
        }
    }

    fn handle_ipc(ui: &Rc<RefCell<Ui>>, cmd: Ipc) {
        let Ok(mut u) = ui.try_borrow_mut() else {
            return;
        };
        let needs_focus = !matches!(cmd, Ipc::Status | Ipc::Reload);
        let gated = needs_focus
            && !u.focused
            && std::env::var_os("EXILEUI_IGNORE_FOCUS").is_none();
        u.last_cmd = Some((
            Instant::now(),
            if gated {
                format!("{}(gated)", cmd.name())
            } else {
                cmd.name().to_string()
            },
        ));
        if gated {
            return;
        }
        match cmd {
            Ipc::TabPress => {
                u.tab_pressed = Some(Instant::now());
                u.tab_opened = false;
            }
            Ipc::TabRelease => {
                u.tab_pressed = None;
                u.decoder_tab = false;
                u.win_hints.set_visible(false);
                u.apply_input_regions();
                u.apply_opacity();
            }
            Ipc::DecoderPress => {
                u.dec_pressed = Some(Instant::now());
                u.dec_opened = false;
            }
            Ipc::DecoderRelease => {
                u.dec_pressed = None;
                u.decoder_tab = false;
                u.apply_input_regions();
                u.apply_opacity();
            }
            Ipc::DecoderLock => {
                u.decoder_locked = !u.decoder_locked;
                u.persisted.pos.decoder_locked = Some(u.decoder_locked);
                if !u.decoder_locked {
                    u.decoder_tab = false;
                }
                u.apply_input_regions();
                u.apply_opacity();
            }
            Ipc::DecoderAltPress => {
                if u.decoder_tab {
                    u.decoder_locked = !u.decoder_locked;
                    u.persisted.pos.decoder_locked = Some(u.decoder_locked);
                    u.apply_input_regions();
                    u.apply_opacity();
                } else if u.decoder_locked {
                    u.decoder_hidden = true;
                    u.apply_opacity();
                }
            }
            Ipc::DecoderAltRelease => {
                if u.decoder_hidden {
                    u.decoder_hidden = false;
                    u.apply_opacity();
                }
            }
            Ipc::DecoderSelect(n) => {
                if u.decoder_tab {
                    let zones = u.zones.clone();
                    u.decoder.select(n, &zones);
                    u.dirty_decoder = true;
                }
            }
            Ipc::DecoderResetZone => {
                if u.decoder_tab {
                    let zones = u.zones.clone();
                    u.decoder.reset_zone(&zones);
                    u.dirty_decoder = true;
                }
            }
            Ipc::DecoderAlign => {
                u.cfg.decoder.alignment = if u.cfg.decoder.alignment == "vertical" {
                    "horizontal".into()
                } else {
                    "vertical".into()
                };
                u.persisted.pos.decoder_alignment = Some(u.cfg.decoder.alignment.clone());
                u.dirty_decoder = true;
            }
            Ipc::DecoderMBtn => {
                if u.decoder_tab || u.decoder_locked {
                    u.decoder.explanation = !u.decoder.explanation;
                    u.dirty_decoder = true;
                }
            }
            Ipc::GuideToggle => {
                u.guide_visible = !u.guide_visible;
                u.win_guide.set_visible(u.guide_visible);
            }
            Ipc::GuideNext => {
                let ls = u.cfg.guide.leaguestart;
                u.guide.next(ls);
                u.persisted.guide_progress = u.guide.progress as u32;
                u.persisted.save();
                u.dirty_guide = true;
            }
            Ipc::GuidePrev => {
                let ls = u.cfg.guide.leaguestart;
                u.guide.prev(ls);
                u.persisted.guide_progress = u.guide.progress as u32;
                u.persisted.save();
                u.dirty_guide = true;
            }
            Ipc::HintsShow => u.show_hints(),
            Ipc::HintsHide => u.win_hints.set_visible(false),
            Ipc::TimerPause => {
                u.persisted.timer.paused = !u.persisted.timer.paused;
                u.dirty_guide = true;
            }
            Ipc::Reload | Ipc::Status => {}
        }
    }

    fn tick(ui: &Rc<RefCell<Ui>>) {
        let Ok(mut u) = ui.try_borrow_mut() else {
            return;
        };
        if let Some(t) = u.tab_pressed {
            if !u.tab_opened && t.elapsed() >= Duration::from_millis(200) {
                u.tab_opened = true;
                u.open_omni();
            }
        }
        if let Some(t) = u.dec_pressed {
            if !u.dec_opened && t.elapsed() >= Duration::from_millis(250) {
                u.dec_opened = true;
                if u.cfg.decoder.enabled && u.decoder.has_layouts() {
                    u.decoder_tab = true;
                    u.dirty_decoder = true;
                }
            }
        }

        if u.cfg.guide.timer
            && u.guide_visible
            && !u.persisted.timer.paused
            && u.focused
            && u.persisted.timer.current_act < 8
        {
            if u.timer_acc.elapsed() >= Duration::from_secs(1) {
                u.timer_acc = Instant::now();
                u.persisted.timer.current_split += 1;
                u.dirty_guide = true;
            }
        } else {
            u.timer_acc = Instant::now();
        }

        u.apply_opacity();
        u.apply_input_regions();
        u.apply_visibility();

        if !u.decoder_pos_init && (u.decoder_locked || u.decoder_tab) && u.win_decoder.width() > 1 {
            let (mw, mh) = u.monitor_size();
            let w = u.win_decoder.width();
            let h = u.win_decoder.height();
            let x = (mw - w - 40).max(0);
            let y = ((mh - h) / 2).max(0);
            u.decoder_pos = (x, y);
            u.decoder_pos_init = true;
            apply_pos(&u.win_decoder, x, y);
        }

        if u.dirty_decoder {
            u.dirty_decoder = false;
            u.rebuild_decoder();
        }
        if u.dirty_guide {
            u.dirty_guide = false;
            u.rebuild_guide();
        }

        if u.status_acc.elapsed() >= Duration::from_millis(200) {
            u.status_acc = Instant::now();
            let status = u.status_line();
            if let Ok(mut s) = u.shared.lock() {
                s.status = status;
            }
        }
        if u.save_acc.elapsed() >= Duration::from_secs(15) {
            u.save_acc = Instant::now();
            u.persisted.save();
        }
    }

    fn open_omni(&mut self) {
        if self.cfg.decoder.enabled && self.decoder.has_layouts() {
            let dedicated = !self.cfg.decoder.hotkey.is_empty();
            if !dedicated || self.in_town_or_hideout() {
                self.decoder_tab = true;
                self.dirty_decoder = true;
            }
        }
        if self.guide_visible {
            self.show_hints();
        }
    }

    fn show_hints(&mut self) {
        while let Some(c) = self.hints_box.first_child() {
            self.hints_box.remove(&c);
        }
        let keys = hint_keys();
        let text: Vec<String> = self
            .guide
            .lines
            .iter()
            .flat_map(|l| l.segs.iter().map(|s| s.text.to_lowercase()))
            .collect();
        for key in &keys {
            if text.iter().any(|t| t.contains(key)) {
                let file = config::vendored_data_dir()
                    .join("hints")
                    .join(format!("{}.jpg", key.replace(' ', "_")));
                if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(file) {
                    let w = self.win_guide.width().max(200) - 4;
                    let h = ((pb.height() as f64) * (w as f64 / pb.width() as f64)).round() as i32;
                    if let Some(scaled) =
                        pb.scale_simple(w, h.max(1), gdk_pixbuf::InterpType::Bilinear)
                    {
                        let pic = gtk::Picture::new();
                        pic.set_paintable(Some(&gtk::gdk::Texture::for_pixbuf(&scaled)));
                        self.hints_box.append(&pic);
                        self.win_hints.set_visible(true);
                        let y = self.guide_pos.1 - self.win_hints.height().max(20);
                        apply_pos(&self.win_hints, self.guide_pos.0, y.max(0));
                    }
                }
                break;
            }
        }
    }

    fn recommendation_text(&self) -> String {
        if !self.cfg.guide.recommend || self.level == 0 {
            return String::new();
        }
        match self
            .areas
            .get(&self.area)
            .and_then(|e| e.recommendation.clone())
        {
            Some(rec) => rec.replace('|', &format!("| {} |", self.level)),
            None => String::new(),
        }
    }

    fn in_town_or_hideout(&self) -> bool {
        let a = self.area.to_lowercase();
        a.contains("town") || a.contains("hideout")
    }

    fn apply_monitor(&self) {
        let Some((mx, my, _, _)) = self.shared.lock().ok().and_then(|s| s.monitor) else {
            return;
        };
        let Some(disp) = gtk::gdk::Display::default() else {
            return;
        };
        let mons = disp.monitors();
        for i in 0..mons.n_items() {
            if let Some(m) = mons
                .item(i)
                .and_then(|m| m.downcast::<gtk::gdk::Monitor>().ok())
            {
                let g = m.geometry();
                if g.x() == mx && g.y() == my {
                    if gtk4_layer_shell::is_supported() {
                        self.win_guide.set_monitor(Some(&m));
                        self.win_decoder.set_monitor(Some(&m));
                        self.win_hints.set_monitor(Some(&m));
                    }
                    return;
                }
            }
        }
    }

    fn monitor_size(&self) -> (i32, i32) {
        if let Some((_, _, w, h)) = self.shared.lock().ok().and_then(|s| s.monitor) {
            return (w, h);
        }
        if let Some(disp) = gtk::gdk::Display::default() {
            if let Some(monitor) = disp
                .monitors()
                .item(0)
                .and_then(|m| m.downcast::<gtk::gdk::Monitor>().ok())
            {
                let geo = monitor.geometry();
                return (geo.width(), geo.height());
            }
        }
        (1920, 1080)
    }

    fn status_line(&self) -> String {
        let t = &self.persisted.timer;
        let window = self
            .shared
            .lock()
            .map(|s| s.last_window.clone())
            .unwrap_or_default();
        let last = match &self.last_cmd {
            Some((t, name)) => format!("{name}@{}s", t.elapsed().as_secs()),
            None => "none".into(),
        };
        format!(
            "area={} map={} act={} lvl={} char={} class={} focused={} progress={} timer={}/{} paused={} layouts={} decoder={} imgs={} sub={} last={} window={}",
            self.area,
            self.area_name.replace(' ', "_"),
            self.act,
            self.level,
            self.character,
            self.class,
            self.focused,
            self.guide.progress,
            t.total + t.current_split,
            t.current_split,
            t.paused,
            if self.decoder.has_layouts() {
                "yes"
            } else {
                "no"
            },
            if self.decoder_tab {
                "tab"
            } else if self.decoder_locked {
                "locked"
            } else {
                "off"
            },
            self.decoder.loaded.len(),
            self.decoder.subzone.as_deref().unwrap_or("-"),
            last,
            window
        )
    }
}

// --- helpers ---------------------------------------------------------------

fn spawn_tick(ui: Rc<RefCell<Ui>>, rx: Receiver<Event>) {
    let rx = Rc::new(RefCell::new(rx));
    gtk::glib::timeout_add_local(Duration::from_millis(50), move || {
        while let Ok(ev) = rx.borrow().try_recv() {
            Ui::handle_event(&ui, ev);
        }
        Ui::tick(&ui);
        gtk::glib::ControlFlow::Continue
    });
}

fn layer_window(app: &gtk::Application, namespace: &str) -> gtk::ApplicationWindow {
    let win = gtk::ApplicationWindow::builder()
        .application(app)
        .decorated(false)
        .build();
    win.add_css_class("exileui");
    if gtk4_layer_shell::is_supported() {
        win.init_layer_shell();
        win.set_namespace(Some(namespace));
        win.set_layer(Layer::Overlay);
        win.set_keyboard_mode(KeyboardMode::None);
        win.set_exclusive_zone(-1);
        win.set_anchor(Edge::Left, true);
        win.set_anchor(Edge::Top, true);
        win.set_anchor(Edge::Right, false);
        win.set_anchor(Edge::Bottom, false);
    }
    win.set_margin(Edge::Left, 48);
    win.set_margin(Edge::Top, 140);
    win.present();
    win
}

/// GTK windows grow to fit content but do not shrink; layer surfaces need an
/// explicit size after a rebuild or they keep the largest grid they ever had.
fn fit_window(win: &gtk::ApplicationWindow, root: &gtk::Box, min_w: i32) {
    let (_, nat_w, _, _) = root.measure(gtk::Orientation::Horizontal, -1);
    let (_, nat_h, _, _) = root.measure(gtk::Orientation::Vertical, nat_w);
    win.set_default_size(nat_w.max(min_w) + 16, nat_h.max(32) + 16);
}

fn apply_pos(win: &gtk::ApplicationWindow, x: i32, y: i32) {
    win.set_margin(Edge::Left, x);
    win.set_margin(Edge::Top, y);
}

fn wire_guide_drag(drag: &gtk::Image, weak: &Weak<RefCell<Ui>>) {
    let start = Rc::new(Cell::new((0i32, 0i32)));
    let g = gtk::GestureDrag::new();
    {
        let ui = weak.clone();
        let start = start.clone();
        g.connect_drag_begin(move |_, _, _| {
            if let Some(u) = ui.upgrade() {
                if let Ok(u) = u.try_borrow() {
                    start.set(u.guide_pos);
                }
            }
        });
    }
    {
        let ui = weak.clone();
        let start = start.clone();
        g.connect_drag_update(move |_, dx, dy| {
            if let Some(u) = ui.upgrade() {
                if let Ok(mut u) = u.try_borrow_mut() {
                    let (x, y) = (start.get().0 + dx as i32, start.get().1 + dy as i32);
                    u.guide_pos = (x, y);
                    apply_pos(&u.win_guide, x, y);
                    u.persisted.pos.guide_x = Some(x);
                    u.persisted.pos.guide_y = Some(y);
                }
            }
        });
    }
    drag.add_controller(g);
}

fn wire_decoder_drag(drag: &gtk::Image, weak: &Weak<RefCell<Ui>>) {
    let start = Rc::new(Cell::new((0i32, 0i32)));
    let g = gtk::GestureDrag::new();
    {
        let ui = weak.clone();
        let start = start.clone();
        g.connect_drag_begin(move |_, _, _| {
            if let Some(u) = ui.upgrade() {
                if let Ok(u) = u.try_borrow() {
                    start.set(u.decoder_pos);
                }
            }
        });
    }
    {
        let ui = weak.clone();
        let start = start.clone();
        g.connect_drag_update(move |_, dx, dy| {
            if let Some(u) = ui.upgrade() {
                if let Ok(mut u) = u.try_borrow_mut() {
                    let (x, y) = (start.get().0 + dx as i32, start.get().1 + dy as i32);
                    u.decoder_pos = (x, y);
                    u.decoder_auto = false;
                    apply_pos(&u.win_decoder, x, y);
                    u.persisted.pos.decoder_x = Some(x);
                    u.persisted.pos.decoder_y = Some(y);
                }
            }
        });
    }
    drag.add_controller(g);
}

fn hint_keys() -> Vec<String> {
    let mut keys = Vec::new();
    if let Ok(rd) = std::fs::read_dir(config::vendored_data_dir().join("hints")) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(stem) = name.rsplit('.').nth(1) {
                keys.push(stem.replace('_', " ").to_lowercase());
            }
        }
    }
    keys
}

fn flat_button(text: &str) -> gtk::Button {
    let b = gtk::Button::with_label(text);
    b.add_css_class("flat");
    b.set_focusable(false);
    b
}

fn label(text: &str, align: f32) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(align);
    l
}

fn icon_image(file: &str, height: i32) -> gtk::Image {
    let data = config::vendored_data_dir();
    let pb = gdk_pixbuf::Pixbuf::from_file(data.join("ui").join(file))
        .or_else(|_| gdk_pixbuf::Pixbuf::from_file(data.join("icons").join(file)));
    if let Ok(pb) = pb {
        let h = height.max(4);
        let w = ((pb.width() as f64) * (h as f64 / pb.height() as f64)).round() as i32;
        if let Some(scaled) = pb.scale_simple(w, h, gdk_pixbuf::InterpType::Bilinear) {
            let img = gtk::Image::new();
            img.set_paintable(Some(&gtk::gdk::Texture::for_pixbuf(&scaled)));
            img.set_valign(gtk::Align::Center);
            return img;
        }
    }
    let img = gtk::Image::from_icon_name("image-missing-symbolic");
    img.set_pixel_size(height);
    img
}

fn markup(text: &str, color: (u8, u8, u8)) -> String {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<span foreground=\"#{:02x}{:02x}{:02x}\">{}</span>",
        color.0, color.1, color.2, escaped
    )
}

fn css(font_size: i32) -> String {
    format!(
        r#"
        window.exileui {{ background: transparent; }}
        box.panel {{ background: rgba(0,0,0,0.62); border-radius: 4px; padding: 6px; }}
        box.controls {{ background: rgba(0,0,0,0.55); border-radius: 4px; padding: 2px 4px; }}
        label {{ font-family: "Fontin SmallCaps"; font-size: {fs}px; color: #fff; }}
        label.hint {{ font-size: {fsh}px; color: #cfcfcf; }}
        label.reco {{ color: #00ff00; }}
        label.exp {{ color: #fff; padding-left: 6px; }}
        label.num {{ color: #fff; padding: 0 4px; }}
        button.flat {{ background: none; background-image: none; border: none; box-shadow: none; padding: 0 5px; min-width: 0; min-height: 0; }}
        button.flat:hover {{ background: rgba(255,255,255,0.12); }}
        button.flat label {{ color: #fff; }}
        label.crumb {{ color: #bbbbbb; padding: 0 6px; }}
        "#,
        fs = font_size,
        fsh = (font_size - 2).max(8)
    )
}
