use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One layout image on disk. Naming convention (upstream):
/// `{areaid} {variant}_{sub}.jpg`, e.g. `g1_11 1.jpg`, `g1_13_1 2_1.jpg`, `g1_11 x.jpg`.
#[derive(Debug, Clone)]
pub struct ZoneFile {
    pub stem: String,
    pub variant: String,
    pub sub: Option<String>,
    pub path: PathBuf,
}

#[derive(Default, Clone)]
pub struct ZoneIndex {
    by_area: HashMap<String, Vec<ZoneFile>>,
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
                let sub = rest.contains('_').then(|| rest.to_string());
                by_area
                    .entry(area.to_lowercase())
                    .or_default()
                    .push(ZoneFile {
                        stem: stem.to_string(),
                        variant,
                        sub,
                        path,
                    });
            }
        }
        for files in by_area.values_mut() {
            files.sort_by_key(|f| {
                (
                    f.variant.parse::<u32>().unwrap_or(999),
                    f.sub.clone().unwrap_or_default(),
                )
            });
        }
        Self { by_area }
    }

    fn files(&self, area: &str) -> &[ZoneFile] {
        self.by_area
            .get(&area.to_lowercase())
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }
}

#[derive(Debug, Clone)]
pub struct Loaded {
    pub stem: String,
    pub variant: String,
    pub path: PathBuf,
    /// 1-based position used by the digit binds; 0 = not selectable.
    pub index: usize,
    pub rotation: i32,
    pub flip: Option<String>,
}

#[derive(Default)]
pub struct Decoder {
    pub area: String,
    pub subzone: Option<String>,
    pub exclude: HashSet<String>,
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
        self.exclude.clear();
        self.refresh(index);
    }

    pub fn refresh(&mut self, index: &ZoneIndex) {
        let files = index.files(&self.area);
        let has_numeric = files.iter().any(|f| f.variant.parse::<u32>().is_ok());
        let mut chosen: Vec<&ZoneFile> = Vec::new();
        for f in files {
            if self.exclude.contains(&f.variant) {
                continue;
            }
            let show = match &self.subzone {
                Some(s) => (f.variant == *s && f.sub.is_some()) || f.variant == "x",
                None => match f.variant.as_str() {
                    "x" => f.sub.is_none(),
                    "y" => !has_numeric && f.sub.is_none(),
                    _ => f.sub.is_none(),
                },
            };
            if show {
                chosen.push(f);
            }
        }
        self.loaded = chosen
            .into_iter()
            .map(|f| Loaded {
                stem: f.stem.clone(),
                variant: f.variant.clone(),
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

    pub fn select(&mut self, index: usize, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)) else {
            return;
        };
        let variant = item.variant.clone();
        // selecting a variant drills into its sub-layouts (if it has any)
        let has_subs = zones
            .files(&self.area)
            .iter()
            .any(|f| f.variant == variant && f.sub.is_some());
        self.subzone = if has_subs { Some(variant) } else { None };
        self.explanation = false;
        self.refresh(zones);
    }

    pub fn exclude_variant(&mut self, index: usize, zones: &ZoneIndex) {
        let Some(item) = self.loaded.get(index.saturating_sub(1)) else {
            return;
        };
        let v = item.variant.clone();
        if v == "x" || v == "y" {
            return;
        }
        self.exclude.insert(v);
        self.subzone = None;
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

    pub fn reset_zone(&mut self, zones: &ZoneIndex) {
        self.subzone = None;
        self.exclude.clear();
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
    fn groups_variants_and_respects_exclude() {
        let dir = temp_zone_dir(&[
            "g1_11 1.jpg",
            "g1_11 2.jpg",
            "g1_11 x.jpg",
            "g1_11 1_1.jpg",
        ]);
        let index = ZoneIndex::load(&dir);
        let mut d = Decoder::default();
        d.set_area("G1_11", &index);
        // base variants only (sub-images hidden until drilled in) + x
        let stems: Vec<_> = d.loaded.iter().map(|l| l.stem.as_str()).collect();
        assert_eq!(stems, vec!["g1_11 1", "g1_11 2", "g1_11 x"]);

        // drill into variant 1 -> its sub-layouts
        d.select(1, &index);
        assert_eq!(d.subzone.as_deref(), Some("1"));
        let stems: Vec<_> = d.loaded.iter().map(|l| l.stem.as_str()).collect();
        assert_eq!(stems, vec!["g1_11 1_1", "g1_11 x"]);

        // start over, exclude variant 2
        d.reset_zone(&index);
        d.exclude_variant(2, &index);
        let stems: Vec<_> = d.loaded.iter().map(|l| l.stem.as_str()).collect();
        assert_eq!(stems, vec!["g1_11 1", "g1_11 x"]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn y_variant_only_when_no_numeric() {
        let dir = temp_zone_dir(&["g1_1 y.jpg", "g1_1 y_1.jpg"]);
        let index = ZoneIndex::load(&dir);
        let mut d = Decoder::default();
        d.set_area("g1_1", &index);
        assert_eq!(d.loaded.len(), 1);
        assert_eq!(d.loaded[0].stem, "g1_1 y");
        std::fs::remove_dir_all(&dir).ok();
    }
}
