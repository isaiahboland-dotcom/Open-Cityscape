//! Read-only virtual file system over retail `.gro` archives and loose files.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

enum Source {
    Gro { archive: usize, entry: String },
    Loose(PathBuf),
}

/// Case-insensitive asset lookup. Load order (later overrides earlier):
/// 1. Top-level `.gro` archives in the data directory (alphabetical).
/// 2. Loose files under the data directory.
/// 3. Explicit override `.gro` archives (in the order supplied).
pub struct Vfs {
    entries: HashMap<String, Source>,
    display_names: HashMap<String, String>,
    archives: Vec<RefCell<zip::ZipArchive<File>>>,
}

fn clean_display(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

/// Normalizes an engine asset path (`Models\Foo.mdl`) into the lookup key (`models/foo.mdl`).
pub fn normalize_key(raw: &str) -> String {
    clean_display(raw).to_ascii_lowercase()
}

impl Vfs {
    pub fn open(dir: &Path) -> Result<Self, String> {
        Self::open_with_overrides(dir, &[])
    }

    pub fn open_with_overrides(dir: &Path, override_gros: &[PathBuf]) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!("data directory does not exist: {}", dir.display()));
        }
        let mut vfs = Self {
            entries: HashMap::new(),
            display_names: HashMap::new(),
            archives: Vec::new(),
        };

        let mut gro_paths: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|e| format!("read_dir {}: {e}", dir.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| e.eq_ignore_ascii_case("gro"))
            })
            .collect();
        gro_paths.sort();

        for path in gro_paths {
            vfs.load_gro(&path)?;
        }

        vfs.collect_loose(dir, dir);

        for path in override_gros {
            vfs.load_gro(path)?;
        }

        Ok(vfs)
    }

    fn load_gro(&mut self, path: &Path) -> Result<(), String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|e| format!("read zip {}: {e}", path.display()))?;
        let idx = self.archives.len();
        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index_raw(i) else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_string();
            let display = clean_display(&name);
            let key = display.to_ascii_lowercase();
            self.display_names.insert(key.clone(), display);
            self.entries.insert(
                key,
                Source::Gro {
                    archive: idx,
                    entry: name,
                },
            );
        }
        self.archives.push(RefCell::new(archive));
        Ok(())
    }

    fn collect_loose(&mut self, root: &Path, dir: &Path) {
        let Ok(read) = fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() {
                self.collect_loose(root, &path);
            } else if path.is_file() {
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("gro"))
                {
                    continue;
                }
                if let Ok(rel) = path.strip_prefix(root) {
                    let raw = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    let display = clean_display(&raw);
                    let key = display.to_ascii_lowercase();
                    self.display_names.insert(key.clone(), display);
                    self.entries.insert(key, Source::Loose(path));
                }
            }
        }
    }

    /// Returns all `.wld` map paths in the VFS, preserving original casing, sorted case-insensitively.
    pub fn list_maps(&self) -> Vec<String> {
        let mut maps: Vec<String> = self
            .display_names
            .iter()
            .filter(|(k, _)| k.ends_with(".wld"))
            .map(|(_, v)| v.clone())
            .collect();
        maps.sort_by_key(|a| a.to_ascii_lowercase());
        maps
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, raw: &str) -> bool {
        self.entries.contains_key(&normalize_key(raw))
    }

    /// Reads an asset by engine path, or `None` when it is not present or unreadable.
    pub fn read(&self, raw: &str) -> Option<Vec<u8>> {
        match self.entries.get(&normalize_key(raw))? {
            Source::Loose(path) => fs::read(path).ok(),
            Source::Gro { archive, entry } => {
                let mut zip = self.archives[*archive].borrow_mut();
                let mut file = zip.by_name(entry).ok()?;
                let mut buf = Vec::with_capacity(file.size() as usize);
                file.read_to_end(&mut buf).ok()?;
                Some(buf)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn make_temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "opencityscape_vfs_test_{}_{}_{}",
            std::process::id(),
            id,
            label
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_gro(path: &Path, files: &[(&str, &[u8])]) {
        let f = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, data) in files {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn override_gro_precedes_dir_gro_and_loose() {
        let dir = make_temp_dir("override");
        let override_dir = make_temp_dir("override_external");

        write_gro(
            &dir.join("base.gro"),
            &[
                ("Data/both.txt", b"base"),
                ("Data/loose_win.txt", b"base"),
                ("Data/base_only.txt", b"base_only"),
            ],
        );
        fs::create_dir_all(dir.join("Data")).unwrap();
        fs::write(dir.join("Data/both.txt"), b"loose").unwrap();
        fs::write(dir.join("Data/loose_win.txt"), b"loose").unwrap();

        let ov1 = override_dir.join("ov1.gro");
        let ov2 = override_dir.join("ov2.gro");
        write_gro(&ov1, &[("Data/both.txt", b"ov1")]);
        write_gro(&ov2, &[("Data/both.txt", b"ov2")]);

        let vfs = Vfs::open_with_overrides(&dir, &[ov1, ov2]).unwrap();
        assert_eq!(
            vfs.read("data/base_only.txt").as_deref(),
            Some(b"base_only".as_slice())
        );
        assert_eq!(
            vfs.read("data/loose_win.txt").as_deref(),
            Some(b"loose".as_slice())
        );
        assert_eq!(
            vfs.read("data/both.txt").as_deref(),
            Some(b"ov2".as_slice())
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&override_dir);
    }

    #[test]
    fn missing_override_gro_returns_error() {
        let dir = make_temp_dir("missing_ov");
        let missing = dir.join("does_not_exist.gro");
        let err = Vfs::open_with_overrides(&dir, &[missing]).err().unwrap();
        assert!(err.contains("does_not_exist.gro"), "unexpected err: {err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_maps_returns_sorted_wld_paths() {
        let dir = make_temp_dir("list_maps");
        write_gro(
            &dir.join("maps.gro"),
            &[
                ("Worlds/z_last.wld", b"z"),
                ("Worlds\\DM_01_CS.wld", b"d"),
                ("Textures/skip.tex", b"t"),
            ],
        );
        fs::create_dir_all(dir.join("Worlds")).unwrap();
        fs::write(dir.join("Worlds/alpha.WLD"), b"a").unwrap();
        fs::write(dir.join("Worlds/not_a_map.txt"), b"x").unwrap();

        let vfs = Vfs::open(&dir).unwrap();
        assert_eq!(
            vfs.list_maps(),
            vec![
                "Worlds/alpha.WLD".to_string(),
                "Worlds/DM_01_CS.wld".to_string(),
                "Worlds/z_last.wld".to_string(),
            ]
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
