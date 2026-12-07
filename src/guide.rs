use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use serde::Deserialize;

pub type Color = (u8, u8, u8);

pub const WHITE: Color = (255, 255, 255);
pub const ORANGE: Color = (0xFF, 0x81, 0x11);
pub const AREA: Color = (0xFE, 0xC0, 0x76);
pub const LIME: Color = (0, 255, 0);
pub const PURPLE: Color = (0xCC, 0x99, 0xFF);
pub const GOLD: Color = (0xFF, 0xDB, 0x1F);

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RawPage {
    Lines(Vec<String>),
    Cond {
        condition: Vec<String>,
        lines: Vec<String>,
    },
}

impl RawPage {
    pub fn lines(&self) -> &[String] {
        match self {
            RawPage::Lines(v) => v,
            RawPage::Cond { lines, .. } => lines,
        }
    }
    fn condition(&self) -> Option<&[String]> {
        match self {
            RawPage::Cond { condition, .. } => Some(condition),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct RawArea {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub recommendation: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AreaEntry {
    pub act: u32,
    pub name: String,
    pub recommendation: Option<String>,
}

#[derive(Default)]
pub struct Areas {
    map: HashMap<String, AreaEntry>,
}

impl Areas {
    pub fn load(path: &Path) -> Result<Self> {
        let raw: Vec<Vec<RawArea>> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
        let mut map = HashMap::new();
        for (i, act) in raw.iter().enumerate() {
            for a in act {
                map.insert(
                    a.id.to_lowercase(),
                    AreaEntry {
                        act: (i + 1) as u32,
                        name: a.name.clone(),
                        recommendation: a.recommendation.clone(),
                    },
                );
            }
        }
        Ok(Self { map })
    }

    pub fn get(&self, id: &str) -> Option<&AreaEntry> {
        self.map.get(&id.to_lowercase())
    }

    /// Act number for an area; falls back to the `gN_` prefix like upstream.
    pub fn act_of(&self, id: &str) -> u32 {
        if let Some(e) = self.get(id) {
            return e.act;
        }
        let low = id.to_lowercase();
        if let Some(rest) = low.strip_prefix('g') {
            if let Some(d) = rest.chars().next().and_then(|c| c.to_digit(10)) {
                return d;
            }
        }
        0
    }

    pub fn display_name(&self, id: &str) -> Option<String> {
        self.get(id).map(|e| trim_paren(&e.name))
    }
}

fn trim_paren(s: &str) -> String {
    match s.find('(') {
        Some(p) => s[..p].trim_end().to_string(),
        None => s.to_string(),
    }
}

/// Labels for PoE2 acts: a1..a4, int 1..3, epilogue.
pub fn act_label(act: u32) -> String {
    match act {
        1..=4 => format!("a{act}"),
        5 => "int 1".into(),
        6 => "int 2".into(),
        7 => "int 3".into(),
        8.. => "epilogue".into(),
        _ => String::new(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SegKind {
    Text,
    Img,
}

#[derive(Debug, Clone)]
pub struct Seg {
    pub kind: SegKind,
    pub text: String,
    pub color: Color,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub segs: Vec<Seg>,
    pub hint: bool,
    pub optional: bool,
    pub bullet: bool,
}

pub struct Guide {
    pub pages: Vec<RawPage>,
    pub progress: usize,
    pub target_area: String,
    pub lines: Vec<Line>,
    pub last_manual: Option<Instant>,
}

impl Guide {
    pub fn empty() -> Self {
        Self {
            pages: Vec::new(),
            progress: 0,
            target_area: String::new(),
            lines: Vec::new(),
            last_manual: None,
        }
    }

    pub fn load(guide_path: &Path, progress: u32) -> Result<Self> {
        let acts: Vec<Vec<RawPage>> = serde_json::from_str(&std::fs::read_to_string(guide_path)?)?;
        let pages: Vec<RawPage> = acts.into_iter().flatten().collect();
        let progress = (progress as usize).min(pages.len().saturating_sub(1));
        Ok(Self {
            pages,
            progress,
            target_area: String::new(),
            lines: Vec::new(),
            last_manual: None,
        })
    }

    fn condition_ok(page: &RawPage, leaguestart: bool) -> bool {
        match page.condition() {
            None => true,
            Some(c) => match c.first().map(String::as_str) {
                Some("league-start") => {
                    let want = c.get(1).map(String::as_str).unwrap_or("yes");
                    (want == "yes") == leaguestart
                }
                // bandit conditions are PoE1-only; PoE2 guides don't use them
                _ => true,
            },
        }
    }

    fn skip_bad_conditions(&mut self, leaguestart: bool) {
        while self.progress + 1 < self.pages.len()
            && !Self::condition_ok(&self.pages[self.progress], leaguestart)
        {
            self.progress += 1;
        }
    }

    pub fn next(&mut self, leaguestart: bool) {
        if self.progress + 1 < self.pages.len() {
            self.progress += 1;
            self.skip_bad_conditions(leaguestart);
        }
        self.last_manual = Some(Instant::now());
    }

    pub fn prev(&mut self, leaguestart: bool) {
        if self.progress > 0 {
            self.progress -= 1;
            while self.progress > 0 && !Self::condition_ok(&self.pages[self.progress], leaguestart)
            {
                self.progress -= 1;
            }
        }
        self.last_manual = Some(Instant::now());
    }

    /// Recompute the rendered page for the current settings.
    pub fn rebuild(
        &mut self,
        leaguestart: bool,
        optionals: bool,
        recommend: bool,
        areas: &Areas,
        current_act: u32,
    ) {
        self.skip_bad_conditions(leaguestart);
        let Some(page) = self.pages.get(self.progress) else {
            self.lines.clear();
            self.target_area.clear();
            return;
        };
        let raw = page.lines();

        // target area: last `areaidX` token, ignoring hint lines and the wrong run type
        self.target_area.clear();
        for line in raw {
            if leaguestart && line.contains("twinkrun:")
                || !leaguestart && line.contains("leaguestart:")
            {
                continue;
            }
            if line.contains("(hint)_") || !line.contains("areaid") {
                continue;
            }
            let cut = cut_comment(line);
            for tok in cut.split_whitespace() {
                if tok.contains("areaid") {
                    self.target_area = tok
                        .replace("areaid", "")
                        .to_lowercase()
                        .trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
                        .to_string();
                }
            }
        }

        // filter + parse lines
        let mut lines = Vec::new();
        let mut inherit = LineKind::None;
        for raw_line in raw {
            let trimmed = raw_line.trim_start();
            let hint = trimmed.starts_with("(hint)");
            let kind = line_kind(trimmed);
            if !hint {
                inherit = kind;
            }
            let effective = if hint { inherit } else { kind };
            let keep = match effective {
                LineKind::Optional => optionals,
                LineKind::League => leaguestart,
                LineKind::Twink => !leaguestart,
                LineKind::None => true,
            };
            if !keep || trimmed.contains("quest-check") {
                continue;
            }
            if let Some(line) =
                parse_line(raw_line, hint, recommend, areas, current_act, leaguestart)
            {
                lines.push(line);
            }
        }
        let count = lines.iter().filter(|l| !l.hint).count();
        if count > 1 {
            for l in &mut lines {
                l.bullet = !l.hint;
            }
        }
        self.lines = lines;
    }

    /// Auto-advance when the player enters the target area. Returns true if advanced.
    pub fn on_area(&mut self, area_id: &str, leaguestart: bool) -> bool {
        if self.target_area.is_empty() || area_id != self.target_area {
            return false;
        }
        if let Some(t) = self.last_manual {
            if t.elapsed().as_millis() < 2000 {
                return false;
            }
        }
        self.next(leaguestart);
        self.target_area.clear();
        true
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LineKind {
    None,
    Optional,
    League,
    Twink,
}

fn line_kind(s: &str) -> LineKind {
    if s.starts_with("optional:") {
        LineKind::Optional
    } else if s.starts_with("leaguestart:") {
        LineKind::League
    } else if s.starts_with("twinkrun:") {
        LineKind::Twink
    } else {
        LineKind::None
    }
}

fn cut_comment(s: &str) -> &str {
    match s.find(" ;;") {
        Some(p) => &s[..p],
        None => s,
    }
}

fn parse_hex(s: &str) -> Option<Color> {
    let s = s.trim_start_matches('#').to_lowercase();
    match s.as_str() {
        "red" => return Some((255, 0, 0)),
        "lime" | "green" => return Some((0, 255, 0)),
        "aqua" | "cyan" => return Some((0, 255, 255)),
        "fuchsia" | "magenta" => return Some((255, 0, 255)),
        "yellow" => return Some((255, 255, 0)),
        "orange" => return Some((255, 165, 0)),
        "white" => return Some(WHITE),
        "gray" | "grey" => return Some((160, 160, 160)),
        _ => {}
    }
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some((r, g, b))
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_line(
    raw: &str,
    hint: bool,
    recommend: bool,
    areas: &Areas,
    current_act: u32,
    _leaguestart: bool,
) -> Option<Line> {
    let mut body = cut_comment(raw.trim());
    let mut optional = false;
    loop {
        let mut stripped = false;
        for prefix in ["optional:", "leaguestart:", "twinkrun:"] {
            if let Some(rest) = body.strip_prefix(prefix) {
                optional |= prefix == "optional:";
                body = rest.trim_start();
                stripped = true;
            }
        }
        if !stripped {
            break;
        }
    }

    let mut segs: Vec<Seg> = Vec::new();
    let mut kill = false;
    let mut purple_next = false;
    for tok in body.split_whitespace() {
        if tok == "," || tok.starts_with(',') {
            continue;
        }
        if let Some(start) = tok.find("(img:") {
            let rest = &tok[start + 5..];
            if let Some(end) = rest.find(')') {
                let name = rest[..end].replace(' ', "_");
                purple_next = name == "arena" || name == "in-out2";
                segs.push(Seg {
                    kind: SegKind::Img,
                    text: name,
                    color: WHITE,
                });
            }
            kill = false;
            continue;
        }

        // text token
        let mut text = tok.to_string();
        let mut color: Option<Color> = None;

        if let Some(p) = text.find("(color:") {
            let rest = &text[p + 7..];
            if let Some(end) = rest.find(')') {
                color = parse_hex(&rest[..end]);
                let prefix_len = p + 7 + end + 1;
                text = format!("{}{}", &text[..p], &text[prefix_len..]);
            }
        }
        if text.is_empty() {
            continue;
        }
        if text.contains("(hint)") {
            text = text.replace("(hint)", "");
        }
        if text.is_empty() {
            continue;
        }

        let has_areaid = text.contains("areaid");
        let has_quest = text.contains("(quest:");
        let had_angle = text.contains('<');
        let had_arena = text.contains("arena:");

        if let Some(p) = text.find("(lvl:") {
            let rest = &text[p + 5..];
            if let Some(end) = rest.find(')') {
                let lvl = &rest[..end];
                if !recommend {
                    continue;
                }
                text = lvl.to_string();
            }
        }
        if let Some(p) = text.find("(quest:") {
            let rest = &text[p + 7..];
            if let Some(end) = rest.find(')') {
                text = format!("{}{}", &text[..p], rest[..end].replace('_', " "));
            }
        }
        text = text
            .replace('<', "")
            .replace('>', "")
            .replace("arena:", "")
            .replace("(a11)", "(epilogue)");

        if has_areaid {
            let id = text
                .replace("areaid", "")
                .trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
                .to_lowercase();
            let name = areas
                .display_name(&id)
                .unwrap_or_else(|| id.replace('_', " "));
            let act = areas.act_of(&id);
            text = if act != 0 && act != current_act && !id.contains("labyrinth") {
                format!("{} | {}", act_label(act), name)
            } else {
                name
            };
        } else {
            text = text.replace('_', " ");
        }
        if text.trim().is_empty() {
            continue;
        }

        let mut c = color.unwrap_or(WHITE);
        if color.is_none() {
            if has_areaid {
                c = AREA;
            } else if has_quest {
                c = LIME;
            } else if had_angle {
                c = GOLD;
            } else if purple_next {
                c = PURPLE;
            } else if kill || had_arena {
                c = ORANGE;
            }
        }
        purple_next = false;

        if text.eq_ignore_ascii_case("kill") {
            kill = true;
        } else {
            kill = false;
        }
        segs.push(Seg {
            kind: SegKind::Text,
            text,
            color: c,
        });
    }
    if segs.is_empty() {
        return None;
    }
    Some(Line {
        segs,
        hint,
        optional,
        bullet: false,
    })
}

/// PoE2 exp penalty: safe-zone of `3 + level/16`, `((lvl+5)/(lvl+5+diff^2.5))^1.3`.
pub fn exp_percent(level: u32, area_level: u32, town_or_hideout: bool) -> String {
    if level == 0 {
        return String::new();
    }
    if town_or_hideout {
        return "100%".into();
    }
    let safezone = 3 + level / 16;
    let raw_diff = (level as i64 - area_level as i64).unsigned_abs() as u32;
    let diff = raw_diff.saturating_sub(safezone);
    let multi = ((level as f64 + 5.0) / (level as f64 + 5.0 + (diff as f64).powf(2.5)))
        .powf(1.3)
        .max(0.01);
    format!("{}%", (multi * 100.0).round() as u32)
}

pub fn format_secs(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn areas() -> Areas {
        Areas::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/areas-2.json")).unwrap()
    }

    fn guide_from(json: &str) -> Guide {
        let pages: Vec<RawPage> = serde_json::from_str(json).unwrap();
        Guide {
            pages,
            progress: 0,
            target_area: String::new(),
            lines: Vec::new(),
            last_manual: None,
        }
    }

    #[test]
    fn markup_color_and_area_translation() {
        let g = {
            let mut g =
                guide_from(r#"[["(color:red)info: hello", "enter areaidg1_town ;; clearfell"]]"#);
            g.rebuild(true, true, true, &areas(), 1);
            g
        };
        assert_eq!(g.target_area, "g1_town");
        let line0 = &g.lines[0];
        assert_eq!(line0.segs[0].text, "info:");
        assert_eq!(line0.segs[0].color, (255, 0, 0));
        assert_eq!(line0.segs[1].text, "hello");
        assert_eq!(line0.segs[1].color, WHITE);
        let line1 = &g.lines[1];
        assert_eq!(line1.segs[1].text, "clearfell encampment");
        assert_eq!(line1.segs[1].color, AREA);
    }

    #[test]
    fn area_in_other_act_gets_prefix() {
        let mut g = guide_from(r#"[["enter areaidg1_town"]]"#);
        g.rebuild(true, true, true, &areas(), 2);
        assert_eq!(g.lines[0].segs[1].text, "a1 | clearfell encampment");
    }

    #[test]
    fn optional_and_run_type_filtering() {
        let mut g = guide_from(
            r#"[["normal", "optional: skip me", "(hint)_ continues optional", "leaguestart: ls only", "twinkrun: twink only"]]"#,
        );
        g.rebuild(true, false, true, &areas(), 1);
        let texts: Vec<String> = g
            .lines
            .iter()
            .map(|l| {
                l.segs
                    .iter()
                    .map(|s| s.text.clone())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        assert_eq!(texts, vec!["normal", "ls only"]);
    }

    #[test]
    fn condition_pages_skipped() {
        let mut g = guide_from(
            r#"[{"condition": ["league-start", "no"], "lines": ["twink page"]}, ["league page"]]"#,
        );
        g.rebuild(true, true, true, &areas(), 1);
        assert_eq!(g.progress, 1);
    }

    #[test]
    fn advances_on_target_area() {
        let mut g = guide_from(r#"[["enter areaidg1_town"], ["next page"]]"#);
        g.rebuild(true, true, true, &areas(), 1);
        assert_eq!(g.target_area, "g1_town");
        assert!(g.on_area("g1_town", true));
        assert_eq!(g.progress, 1);
    }

    #[test]
    fn exp_penalty() {
        assert_eq!(exp_percent(10, 10, false), "100%");
        assert_eq!(exp_percent(10, 10, true), "100%");
        assert_eq!(exp_percent(10, 30, false), "1%");
        assert_eq!(exp_percent(0, 10, false), "");
    }
}
