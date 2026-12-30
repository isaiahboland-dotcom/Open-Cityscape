use std::fs;
use std::path::{Path, PathBuf};

/// Persistent user configuration for OpenCityscape Studio.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StudioConfig {
    pub last_game_dir: Option<PathBuf>,
}

/// Returns the platform-appropriate path for `opencityscape/studio.cfg`.
pub fn config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(|dir| PathBuf::from(dir).join("opencityscape").join("studio.cfg"))
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(xdg).join("opencityscape").join("studio.cfg"));
        }
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("opencityscape")
                    .join("studio.cfg")
            })
    }
}

impl StudioConfig {
    /// Loads configuration from the default platform path, returning defaults on any error.
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    /// Saves configuration to the default platform path, ignoring errors so UI workflows
    /// are never disrupted.
    pub fn save(&self) {
        if let Some(path) = config_path() {
            let _ = self.save_to(&path);
        }
    }

    /// Loads configuration from an explicit file path. Never panics or fails on missing/unreadable files.
    pub fn load_from(path: &Path) -> Self {
        let Ok(contents) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg = Self::default();
        for line in contents.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(value) = trimmed.strip_prefix("last_game_dir=") {
                let value = value.trim();
                if !value.is_empty() {
                    cfg.last_game_dir = Some(PathBuf::from(value));
                }
            }
        }
        cfg
    }

    /// Writes configuration to an explicit file path, creating parent directories if needed.
    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
            }
        }
        let mut out = String::new();
        if let Some(dir) = &self.last_game_dir {
            out.push_str("last_game_dir=");
            out.push_str(&dir.to_string_lossy());
            out.push('\n');
        }
        fs::write(path, out).map_err(|e| format!("write {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_cfg_path(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("ocs_studio_cfg_{tag}_{nanos}"))
            .join("studio.cfg")
    }

    #[test]
    fn test_config_roundtrip() {
        let path = temp_cfg_path("roundtrip");
        let original = StudioConfig {
            last_game_dir: Some(PathBuf::from("/tmp/example/Carnivores Cityscape")),
        };
        original.save_to(&path).unwrap();
        let loaded = StudioConfig::load_from(&path);
        assert_eq!(loaded, original);

        let empty = StudioConfig {
            last_game_dir: None,
        };
        empty.save_to(&path).unwrap();
        let loaded_empty = StudioConfig::load_from(&path);
        assert_eq!(loaded_empty, empty);

        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn test_config_missing_file_returns_default() {
        let path = temp_cfg_path("missing");
        let loaded = StudioConfig::load_from(&path);
        assert_eq!(loaded, StudioConfig::default());
    }
}
