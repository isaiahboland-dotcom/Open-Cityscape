use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use se1_import::gro::{normalize_gro_path, pack_override, GroPackOptions};

const RETAIL_GRO_NAMES: &[&str] = &["Carnivores_CS_1_00.gro", "Carnivores_CS_Sound.gro"];

/// Classified asset kind for filtering and inspector dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AssetKind {
    Tex,
    Mdl,
    Wld,
    Other,
}

impl AssetKind {
    pub fn from_path(rel_path: &str) -> Self {
        match Path::new(rel_path)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("tex") => AssetKind::Tex,
            Some("mdl") => AssetKind::Mdl,
            Some("wld") => AssetKind::Wld,
            _ => AssetKind::Other,
        }
    }
}

/// Backing storage location for an indexed retail asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetSource {
    Gro {
        archive_path: PathBuf,
        entry_name: String,
    },
    Loose(PathBuf),
}

/// Single indexed virtual asset entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetEntry {
    pub rel_path: String,
    pub kind: AssetKind,
    pub source: AssetSource,
    pub size: u64,
}

/// Virtual asset index combining retail `.gro` archives, loose files,
/// and a non-destructive in-memory map of staged overrides.
#[derive(Debug, Default)]
pub struct AssetIndex {
    pub game_dir: Option<PathBuf>,
    pub entries: BTreeMap<String, AssetEntry>,
    pub staged: BTreeMap<String, Vec<u8>>,
}

impl AssetIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Indexes `Carnivores_CS_1_00.gro`, `Carnivores_CS_Sound.gro`, and all loose files
    /// under `dir`. Loose files override `.gro` entries with matching normalized paths.
    pub fn load_from_game_dir(dir: &Path) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!("game directory does not exist: {}", dir.display()));
        }

        let mut index = Self {
            game_dir: Some(dir.to_path_buf()),
            entries: BTreeMap::new(),
            staged: BTreeMap::new(),
        };

        // 1. Index known retail .gro archives (case-insensitive top-level match).
        let top_entries =
            fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
        let mut gro_paths: Vec<PathBuf> = Vec::new();
        for entry in top_entries {
            let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if RETAIL_GRO_NAMES
                .iter()
                .any(|target| target.eq_ignore_ascii_case(name))
            {
                gro_paths.push(path);
            }
        }
        gro_paths.sort();

        for gro_path in gro_paths {
            let file =
                File::open(&gro_path).map_err(|e| format!("open {}: {e}", gro_path.display()))?;
            let mut archive = zip::ZipArchive::new(file)
                .map_err(|e| format!("read zip {}: {e}", gro_path.display()))?;
            for i in 0..archive.len() {
                let entry = archive
                    .by_index(i)
                    .map_err(|e| format!("zip entry {i} in {}: {e}", gro_path.display()))?;
                if entry.is_dir() {
                    continue;
                }
                let raw_name = entry.name().to_string();
                let Ok(rel_path) = normalize_gro_path(&raw_name) else {
                    continue;
                };
                let size = entry.size();
                index.entries.insert(
                    rel_path.clone(),
                    AssetEntry {
                        kind: AssetKind::from_path(&rel_path),
                        rel_path,
                        source: AssetSource::Gro {
                            archive_path: gro_path.clone(),
                            entry_name: raw_name,
                        },
                        size,
                    },
                );
            }
        }

        // 2. Recursively index loose files (skipping .gro archives themselves).
        collect_loose(dir, dir, &mut index.entries)?;

        Ok(index)
    }

    /// Reads asset bytes, preferring staged overrides over loose files and `.gro` entries.
    /// Returns `(bytes, is_staged)`.
    pub fn read_asset(&self, rel_path: &str) -> Result<(Vec<u8>, bool), String> {
        if let Some(bytes) = self.staged.get(rel_path) {
            return Ok((bytes.clone(), true));
        }

        let entry = self
            .entries
            .get(rel_path)
            .ok_or_else(|| format!("asset not found in index: '{rel_path}'"))?;

        match &entry.source {
            AssetSource::Loose(path) => {
                let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
                Ok((bytes, false))
            }
            AssetSource::Gro {
                archive_path,
                entry_name,
            } => {
                let file = File::open(archive_path)
                    .map_err(|e| format!("open {}: {e}", archive_path.display()))?;
                let mut archive = zip::ZipArchive::new(file)
                    .map_err(|e| format!("read zip {}: {e}", archive_path.display()))?;
                let mut zip_entry = archive.by_name(entry_name).map_err(|e| {
                    format!("entry '{entry_name}' in {}: {e}", archive_path.display())
                })?;
                let mut buf = Vec::with_capacity(zip_entry.size() as usize);
                zip_entry
                    .read_to_end(&mut buf)
                    .map_err(|e| format!("extract '{entry_name}': {e}"))?;
                Ok((buf, false))
            }
        }
    }

    /// Normalizes a raw engine asset path and resolves it against staged overrides and indexed
    /// entries (exact match first, then ASCII case-insensitive fallback).
    pub fn resolve_asset_path(&self, raw_path: &str) -> Option<String> {
        let trimmed = raw_path
            .trim()
            .trim_start_matches(['\\', '/'])
            .trim_start_matches("./");
        if trimmed.is_empty() {
            return None;
        }
        let normalized = normalize_gro_path(trimmed).ok()?;
        if self.staged.contains_key(&normalized) || self.entries.contains_key(&normalized) {
            return Some(normalized);
        }
        if let Some(k) = self
            .staged
            .keys()
            .find(|k| k.eq_ignore_ascii_case(&normalized))
        {
            return Some(k.clone());
        }
        if let Some(k) = self
            .entries
            .keys()
            .find(|k| k.eq_ignore_ascii_case(&normalized))
        {
            return Some(k.clone());
        }
        None
    }

    /// Reads multiple asset paths efficiently, preferring staged overrides over loose files and
    /// grouping `.gro`-backed entries so each `ZipArchive` is opened at most once.
    /// The returned map is keyed by the exact `raw_path` strings passed in.
    pub fn read_assets_batch(&self, raw_paths: &[String]) -> HashMap<String, Vec<u8>> {
        let mut out: HashMap<String, Vec<u8>> = HashMap::new();
        let mut gro_groups: HashMap<PathBuf, Vec<(String, String)>> = HashMap::new();

        for raw in raw_paths {
            if out.contains_key(raw) {
                continue;
            }
            let Some(resolved) = self.resolve_asset_path(raw) else {
                continue;
            };
            if let Some(bytes) = self.staged.get(&resolved) {
                out.insert(raw.clone(), bytes.clone());
                continue;
            }
            let Some(entry) = self.entries.get(&resolved) else {
                continue;
            };
            match &entry.source {
                AssetSource::Loose(path) => {
                    if let Ok(bytes) = fs::read(path) {
                        out.insert(raw.clone(), bytes);
                    }
                }
                AssetSource::Gro {
                    archive_path,
                    entry_name,
                } => {
                    gro_groups
                        .entry(archive_path.clone())
                        .or_default()
                        .push((raw.clone(), entry_name.clone()));
                }
            }
        }

        for (archive_path, items) in gro_groups {
            let Ok(file) = File::open(&archive_path) else {
                continue;
            };
            let Ok(mut archive) = zip::ZipArchive::new(file) else {
                continue;
            };
            for (raw_key, entry_name) in items {
                let Ok(mut zip_entry) = archive.by_name(&entry_name) else {
                    continue;
                };
                let mut buf = Vec::with_capacity(zip_entry.size() as usize);
                if zip_entry.read_to_end(&mut buf).is_ok() {
                    out.insert(raw_key, buf);
                }
            }
        }

        out
    }

    pub fn stage_override(&mut self, rel_path: String, bytes: Vec<u8>) {
        self.staged.insert(rel_path, bytes);
    }

    pub fn stage_new_asset(
        &mut self,
        raw_rel_path: &str,
        bytes: Vec<u8>,
    ) -> Result<String, String> {
        let rel_path = normalize_gro_path(raw_rel_path).map_err(|e| e.to_string())?;
        self.staged.insert(rel_path.clone(), bytes);
        Ok(rel_path)
    }

    pub fn revert_override(&mut self, rel_path: &str) -> bool {
        self.staged.remove(rel_path).is_some()
    }

    pub fn revert_all_overrides(&mut self) -> usize {
        let count = self.staged.len();
        self.staged.clear();
        count
    }

    pub fn is_staged(&self, rel_path: &str) -> bool {
        self.staged.contains_key(rel_path)
    }

    pub fn staged_count(&self) -> usize {
        self.staged.len()
    }

    /// Returns a sorted union of indexed retail/loose entries and staged overrides,
    /// so newly added or `.gro`-imported assets appear in the browser.
    pub fn visible_entries(&self) -> Vec<(String, AssetKind)> {
        let mut map: BTreeMap<String, AssetKind> = self
            .entries
            .iter()
            .map(|(k, v)| (k.clone(), v.kind))
            .collect();
        for k in self.staged.keys() {
            map.entry(k.clone())
                .or_insert_with(|| AssetKind::from_path(k));
        }
        map.into_iter().collect()
    }

    /// Imports all non-directory entries from an existing `.gro` PKZIP archive
    /// into the staged overrides layer so modders can reopen and continue editing.
    pub fn import_override_gro(&mut self, gro_path: &Path) -> Result<usize, String> {
        let file = File::open(gro_path).map_err(|e| format!("open {}: {e}", gro_path.display()))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|e| format!("read zip {}: {e}", gro_path.display()))?;
        let mut count = 0usize;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("zip entry {i} in {}: {e}", gro_path.display()))?;
            if entry.is_dir() {
                continue;
            }
            let raw_name = entry.name().to_string();
            let rel_path = normalize_gro_path(&raw_name)
                .map_err(|e| format!("invalid path '{raw_name}' in {}: {e}", gro_path.display()))?;
            let mut buf = Vec::with_capacity(entry.size() as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|e| format!("extract '{raw_name}': {e}"))?;
            self.staged.insert(rel_path, buf);
            count += 1;
        }
        Ok(count)
    }

    /// Exports all staged overrides into a non-destructive PKZIP `.gro` archive.
    /// Returns the number of exported entries.
    pub fn export_override_gro(&self, output_path: &Path) -> Result<usize, String> {
        self.export_override_gro_with_options(output_path, GroPackOptions::default())
    }

    /// Exports all staged overrides into a `.gro` archive with custom pack options.
    pub fn export_override_gro_with_options(
        &self,
        output_path: &Path,
        opts: GroPackOptions,
    ) -> Result<usize, String> {
        let count = self.staged.len();
        let gro_bytes = pack_override(
            self.staged.iter().map(|(k, v)| (k.as_str(), v.as_slice())),
            opts,
        )
        .map_err(|e| e.to_string())?;
        if let Some(parent) = output_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
            }
        }
        fs::write(output_path, gro_bytes)
            .map_err(|e| format!("write {}: {e}", output_path.display()))?;
        Ok(count)
    }
}

fn collect_loose(
    root: &Path,
    dir: &Path,
    entries: &mut BTreeMap<String, AssetEntry>,
) -> Result<(), String> {
    let read = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in read {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_loose(root, &path, entries)?;
        } else if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("gro") {
                    continue;
                }
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let raw_rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let Ok(rel_path) = normalize_gro_path(&raw_rel) else {
                continue;
            };
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            entries.insert(
                rel_path.clone(),
                AssetEntry {
                    kind: AssetKind::from_path(&rel_path),
                    rel_path,
                    source: AssetSource::Loose(path),
                    size,
                },
            );
        }
    }
    Ok(())
}

/// Tree node used to display filtered assets as collapsible folders in the UI.
#[derive(Debug, Default)]
pub struct FolderNode {
    pub dirs: BTreeMap<String, FolderNode>,
    pub files: Vec<String>,
}

impl FolderNode {
    pub fn build<'a>(paths: impl IntoIterator<Item = &'a str>) -> Self {
        let mut root = Self::default();
        for path in paths {
            let parts: Vec<&str> = path.split('/').collect();
            let mut node = &mut root;
            for dir in &parts[..parts.len().saturating_sub(1)] {
                node = node.dirs.entry((*dir).to_string()).or_default();
            }
            node.files.push(path.to_string());
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ocs_studio_vfs_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_asset_index_gro_loose_stage_revert_and_export() {
        let dir = make_temp_dir("roundtrip");
        let gro_bytes = pack_override(
            [
                ("Textures/Wall.tex", b"gro_wall".as_slice()),
                ("Models/Crate.mdl", b"gro_crate".as_slice()),
            ],
            GroPackOptions::default(),
        )
        .unwrap();
        fs::write(dir.join("Carnivores_CS_1_00.gro"), gro_bytes).unwrap();
        fs::create_dir_all(dir.join("Textures")).unwrap();
        fs::write(dir.join("Textures/Wall.tex"), b"loose_wall").unwrap();
        fs::write(dir.join("TestMap.wld"), b"loose_wld").unwrap();

        let mut idx = AssetIndex::load_from_game_dir(&dir).unwrap();
        assert_eq!(idx.entries.len(), 3);
        assert_eq!(idx.entries["Textures/Wall.tex"].kind, AssetKind::Tex);
        assert_eq!(idx.entries["Models/Crate.mdl"].kind, AssetKind::Mdl);
        assert_eq!(idx.entries["TestMap.wld"].kind, AssetKind::Wld);

        // Loose file overrides .gro entry.
        let (wall, staged) = idx.read_asset("Textures/Wall.tex").unwrap();
        assert!(!staged);
        assert_eq!(wall, b"loose_wall");

        // Gro entry reads cleanly.
        let (crate_data, staged) = idx.read_asset("Models/Crate.mdl").unwrap();
        assert!(!staged);
        assert_eq!(crate_data, b"gro_crate");

        // Staging overrides in memory without touching disk.
        idx.stage_override("Models/Crate.mdl".to_string(), b"mod_crate".to_vec());
        assert_eq!(idx.staged_count(), 1);
        assert!(idx.is_staged("Models/Crate.mdl"));
        let (mod_crate, staged) = idx.read_asset("Models/Crate.mdl").unwrap();
        assert!(staged);
        assert_eq!(mod_crate, b"mod_crate");

        // Case-insensitive resolve and batch read across staged, loose, and .gro entries.
        assert_eq!(
            idx.resolve_asset_path(r"textures\wall.tex").as_deref(),
            Some("Textures/Wall.tex")
        );
        assert_eq!(
            idx.resolve_asset_path(r"MODELS\CRATE.MDL").as_deref(),
            Some("Models/Crate.mdl")
        );
        assert!(idx.resolve_asset_path("Textures/Missing.tex").is_none());
        let batch = idx.read_assets_batch(&[
            r"textures\wall.tex".to_string(),
            r"Models\Crate.mdl".to_string(),
            "Textures/Missing.tex".to_string(),
        ]);
        assert_eq!(batch.len(), 2);
        assert_eq!(batch[r"textures\wall.tex"], b"loose_wall");
        assert_eq!(batch[r"Models\Crate.mdl"], b"mod_crate");

        // Export override .gro and verify contents.
        let out_gro = dir.join("out/my_mod.gro");
        let count = idx.export_override_gro(&out_gro).unwrap();
        assert_eq!(count, 1);
        let file = File::open(&out_gro).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut extracted = Vec::new();
        archive
            .by_name("Models/Crate.mdl")
            .unwrap()
            .read_to_end(&mut extracted)
            .unwrap();
        assert_eq!(extracted, b"mod_crate");

        // Reverting restores original source.
        assert!(idx.revert_override("Models/Crate.mdl"));
        let (restored, staged) = idx.read_asset("Models/Crate.mdl").unwrap();
        assert!(!staged);
        assert_eq!(restored, b"gro_crate");

        // Folder tree helper.
        let tree = FolderNode::build(["Models/Crate.mdl", "Textures/Wall.tex", "TestMap.wld"]);
        assert_eq!(tree.files, vec!["TestMap.wld"]);
        assert!(tree.dirs.contains_key("Models"));
        assert!(tree.dirs.contains_key("Textures"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_import_gro_new_asset_visible_and_revert_all() {
        let dir = make_temp_dir("import_gro");
        let base_gro = pack_override(
            [("Textures/Base.tex", b"base_tex".as_slice())],
            GroPackOptions::default(),
        )
        .unwrap();
        fs::write(dir.join("Carnivores_CS_1_00.gro"), base_gro).unwrap();

        let mod_gro_path = dir.join("my_mod.gro");
        let mod_gro = pack_override(
            [
                ("Textures/Base.tex", b"mod_base_tex".as_slice()),
                ("Sounds/Roar.wav", b"roar_data".as_slice()),
            ],
            GroPackOptions::default(),
        )
        .unwrap();
        fs::write(&mod_gro_path, mod_gro).unwrap();

        let mut idx = AssetIndex::load_from_game_dir(&dir).unwrap();
        assert_eq!(idx.visible_entries().len(), 1);

        let imported = idx.import_override_gro(&mod_gro_path).unwrap();
        assert_eq!(imported, 2);
        assert_eq!(idx.staged_count(), 2);

        let (base_bytes, staged) = idx.read_asset("Textures/Base.tex").unwrap();
        assert!(staged);
        assert_eq!(base_bytes, b"mod_base_tex");

        let (roar_bytes, staged) = idx.read_asset("Sounds/Roar.wav").unwrap();
        assert!(staged);
        assert_eq!(roar_bytes, b"roar_data");

        let added = idx
            .stage_new_asset(r"Models\Custom\Dino.mdl", b"new_mdl".to_vec())
            .unwrap();
        assert_eq!(added, "Models/Custom/Dino.mdl");
        assert!(idx
            .stage_new_asset("../escape.mdl", b"bad".to_vec())
            .is_err());

        let visible = idx.visible_entries();
        assert_eq!(visible.len(), 3);
        assert!(visible.contains(&("Models/Custom/Dino.mdl".to_string(), AssetKind::Mdl)));
        assert!(visible.contains(&("Sounds/Roar.wav".to_string(), AssetKind::Other)));
        assert!(visible.contains(&("Textures/Base.tex".to_string(), AssetKind::Tex)));

        let cleared = idx.revert_all_overrides();
        assert_eq!(cleared, 3);
        assert_eq!(idx.staged_count(), 0);
        assert_eq!(idx.visible_entries().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }
}
