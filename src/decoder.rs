use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One layout image on disk. Naming convention (upstream):
/// `{areaid} {path}.jpg`, e.g. `g1_5 1.jpg`, `g1_5 1_3.jpg`, `g1_5 1_3_1.jpg`.
/// `path` is the space-separated-free part after the area id; underscores form
/// a tree: `1` → `1_3` → `1_3_1`.
#[derive(Debug, Clone)]
pub struct ZoneFile {
    pub stem: String,
    /// Full node path, e.g. `1`, `1_3`, `1_3_1`, `x`.
    pub rest: String,
    /// First component of `rest` (kept for ordering/fallback logic).
    pub variant: String,
    pub path: PathBuf,
}

#[derive(Default, Clone)]
pub struct ZoneIndex {
    by_area: HashMap<String, Vec<ZoneFile>>,
}

fn rest_key(rest: &str) -> Vec<u32> {
    rest.split('_')
        .map(|p| p.parse::<u32>().unwrap_or(u32::MAX))
        .collect()
}

impl ZoneIndex {
    pub fn load(dir: &Path) -> Self {
        let mut by_area: HashMap<String, Vec<ZoneFile>> = HashMap::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let path = entry.path();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext != "jpg" && ext != "png" {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Some((area, rest)) = stem.split_once(' ') else {
                    continue;
                };
                let variant = rest.split('_').next().unwrap_or(rest).to_string();
                by_area
                    .entry(area.to_lowercase())
                    .or_default()
                    .push(ZoneFile {
                        stem: stem.to_string(),
                        rest: rest.to_string(),
                        variant,
                        path,
                    });
            }
        }
        for files in by_area.values_mut() {
            files.sort_by_key(|f| rest_key(&f.rest));
        }
        Self { by_area }
    }

    fn files(&self, area: &str) -> &[ZoneFile] {
        self.by_area
            .get(&area.to_lowercase())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    fn has_children(&self, area: &str, rest: &str) -> bool {
        let prefix = format!("{rest}_");
        self.files(area).iter().any(|f| f.rest.starts_with(&prefix))
    }
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub stem: String,
    pub rest: String,
    pub path: PathBuf,
    /// 1-based position used by the digit binds; 0 = not selectable.
    pub index: usize,
    pub rotation: i32,
    pub flip: Option<String>,
}

#[derive(Default)]
pub struct Decoder {
    pub area: String,
    /// Current drill-down node (`None` = top level).
    pub subzone: Option<String>,
    /// Individually hidden images (isolate / right-click exclude).
    exclude_stems: HashSet<String>,
    rotation: HashMap<String, i32>,
    flip: HashMap<String, String>,
    pub loaded: Vec<Loaded>,
    pub explanation: bool,
}

impl Decoder {
    pub fn set_area(&mut self, area: &str, index: &ZoneIndex) {
        if self.area == area {
            return;
        }
        self.area = area.to_lowercase();
        self.subzone = None;
        self.exclude_stems.clear();
        self.refresh(index);
    }

    pub fn refresh(&mut self, index: &ZoneIndex) {
        let files = index.files(&self.area);
        let mut chosen: Vec<&ZoneFile> = Vec::new();
        match &self.subzone {
            Some(sub) => {
                let prefix = format!("{sub}_");
                for f in files {
                    if !f.rest.starts_with(&prefix) {
                        continue;
                    }
                    // immediate children only: no further underscores
                    if f.rest[prefix.len()..].contains('_') {
                        continue;
                    }
                    if self.exclude_stems.contains(&f.stem) {
                        continue;
                    }
                    chosen.push(f);
                }
            }
            None => {
                let has_numeric = files.iter().any(|f| f.variant.parse::<u32>().is_ok());
                for f in files {
                    // top level only
                    if f.rest.contains('_') {
                        continue;
                    }
                    if self.exclude_stems.contains(&f.stem) {
                        continue;
                    }
                    // `y` is the generic fallback and only shows when there are
                    // no numeric variants at all
                    if f.variant == "y" && has_numeric {
                        continue;
                    }
                    chosen.push(f);
                }
            }
        }
        chosen.sort_by_key(|f| rest_key(&f.rest));
        self.loaded = chosen
            .into_iter()
            .map(|f| Loaded {
                stem: f.stem.clone(),
                rest: f.rest.clone(),
                path: f.path.clone(),
                index: 0,
                rotation: *self.rotation.get(&f.stem).unwrap_or(&0),
                flip: self.flip.get(&f.stem).cloned(),
            })
            .collect();
        for (i, l) in self.loaded.iter_mut().enumerate() {
            l.index = i + 1;
        }
    }

    pub fn has_layouts(&self) -> bool {
        !self.loaded.is_empty()
    }

    /// Drill into a layout that has sub-layouts, or isolate a leaf image.
    pub fn select(&mut self, index: usize, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)).cloned() else {
            return;
        };
        if zones.has_children(&self.area, &item.rest) {
            self.subzone = Some(item.rest.clone());
            self.exclude_stems.clear();
        } else {
            // isolate: hide every other image currently on screen
            for other in &self.loaded {
                if other.stem != item.stem {
                    self.exclude_stems.insert(other.stem.clone());
                }
            }
        }
        self.explanation = false;
        self.refresh(zones);
    }

    /// Right-click: hide/show a single image.
    pub fn exclude_variant(&mut self, index: usize, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)) else {
            return;
        };
        let stem = item.stem.clone();
        if !self.exclude_stems.remove(&stem) {
            self.exclude_stems.insert(stem);
        }
        self.refresh(zones);
    }

    pub fn rotate(&mut self, index: usize, degrees: i32, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)) else {
            return;
        };
        let stem = item.stem.clone();
        let r = self.rotation.entry(stem).or_insert(0);
        *r += degrees;
        if r.abs() >= 360 {
            *r = 0;
        }
        self.refresh(zones);
    }

    pub fn flip(&mut self, index: usize, horizontal: bool, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)) else {
            return;
        };
        let stem = item.stem.clone();
        let want = if horizontal { "h" } else { "v" };
        if self.flip.get(&stem).map(String::as_str) == Some(want) {
            self.flip.remove(&stem);
        } else {
            self.flip.insert(stem, want.into());
        }
        self.refresh(zones);
    }

    pub fn revert(&mut self, index: usize, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)) else {
            return;
        };
        let stem = item.stem.clone();
        self.rotation.remove(&stem);
        self.flip.remove(&stem);
        self.refresh(zones);
    }

    /// Back to the top level for this area.
    pub fn reset_zone(&mut self, zones: &ZoneIndex) {
        self.subzone = None;
        self.exclude_stems.clear();
        self.rotation.clear();
        self.flip.clear();
        self.explanation = false;
        self.refresh(zones);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_zone_dir(files: &[&str]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "exileui-test-{}-{}",
            std::process::id(),
            files.len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            std::fs::write(dir.join(f), b"").unwrap();
        }
        dir
    }

    #[test]
    fn tree_drilldown_and_isolation() {
        let dir = temp_zone_dir(&[
            "g1_5 1.jpg",
            "g1_5 1_1.jpg",
            "g1_5 1_2.jpg",
            "g1_5 1_2_1.jpg",
            "g1_5 1_3.jpg",
        ]);
        let index = ZoneIndex::load(&dir);
        let mut d = Decoder::default();
        d.set_area("G1_5", &index);
        // top level: just the root node
        assert_eq!(d.loaded.len(), 1);
        assert_eq!(d.loaded[0].rest, "1");

        // drill into 1 -> its immediate children only
        d.select(1, &index);
        let rests: Vec<_> = d.loaded.iter().map(|l| l.rest.as_str()).collect();
        assert_eq!(rests, vec!["1_1", "1_2", "1_3"]);

        // 1_2 has a child -> drill again
        d.select(2, &index);
        assert_eq!(d.loaded.len(), 1);
        assert_eq!(d.loaded[0].rest, "1_2_1");

        // reset returns to the top level
        d.reset_zone(&index);
        assert_eq!(d.loaded.len(), 1);
        assert_eq!(d.loaded[0].rest, "1");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn leaf_select_isolates() {
        let dir = temp_zone_dir(&["g1_11 1.jpg", "g1_11 2.jpg", "g1_11 x.jpg"]);
        let index = ZoneIndex::load(&dir);
        let mut d = Decoder::default();
        d.set_area("g1_11", &index);
        assert_eq!(d.loaded.len(), 3);
        // selecting a leaf isolates it
        d.select(2, &index);
        assert_eq!(d.loaded.len(), 1);
        assert_eq!(d.loaded[0].rest, "2");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn y_variant_only_when_no_numeric() {
        let dir = temp_zone_dir(&["g1_1 y.jpg", "g1_1 y_1.jpg"]);
        let index = ZoneIndex::load(&dir);
        let mut d = Decoder::default();
        d.set_area("g1_1", &index);
        assert_eq!(d.loaded.len(), 1);
        assert_eq!(d.loaded[0].rest, "y");
        std::fs::remove_dir_all(&dir).ok();
    }
}
