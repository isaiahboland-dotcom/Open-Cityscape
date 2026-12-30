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

/// Case-insensitive asset lookup. Loose files override `.gro` entries, and later (alphabetical)
/// `.gro` archives override earlier ones, so non-destructive override mods take precedence.
pub struct Vfs {
    entries: HashMap<String, Source>,
    archives: Vec<RefCell<zip::ZipArchive<File>>>,
}

/// Normalizes an engine asset path (`Models\Foo.mdl`) into the lookup key (`models/foo.mdl`).
pub fn normalize_key(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_ascii_lowercase()
}

impl Vfs {
    pub fn open(dir: &Path) -> Result<Self, String> {
        if !dir.is_dir() {
            return Err(format!("data directory does not exist: {}", dir.display()));
        }
        let mut vfs = Self {
            entries: HashMap::new(),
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
            let file = File::open(&path).map_err(|e| format!("open {}: {e}", path.display()))?;
            let mut archive = zip::ZipArchive::new(file)
                .map_err(|e| format!("read zip {}: {e}", path.display()))?;
            let idx = vfs.archives.len();
            for i in 0..archive.len() {
                let Ok(entry) = archive.by_index_raw(i) else {
                    continue;
                };
                if entry.is_dir() {
                    continue;
                }
                let name = entry.name().to_string();
                vfs.entries.insert(
                    normalize_key(&name),
                    Source::Gro {
                        archive: idx,
                        entry: name,
                    },
                );
            }
            vfs.archives.push(RefCell::new(archive));
        }

        vfs.collect_loose(dir, dir);
        Ok(vfs)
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
                    self.entries
                        .insert(normalize_key(&raw), Source::Loose(path));
                }
            }
        }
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
