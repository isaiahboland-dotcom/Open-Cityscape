use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::vfs::AssetIndex;

/// Locates the `opencityscape-engine` binary next to the current Studio executable,
/// falling back to `"opencityscape-engine"` on `PATH`.
pub fn find_engine_binary() -> PathBuf {
    let exe_name = if cfg!(windows) {
        "opencityscape-engine.exe"
    } else {
        "opencityscape-engine"
    };
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            let sibling = dir.join(exe_name);
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    PathBuf::from("opencityscape-engine")
}

/// Builds the command-line arguments used to launch a map in `opencityscape-engine`.
pub fn build_engine_args(
    game_dir: &Path,
    map_rel_path: &str,
    override_gro: Option<&Path>,
) -> Vec<OsString> {
    let mut args = vec![
        OsString::from("--data"),
        game_dir.as_os_str().to_os_string(),
        OsString::from("--map"),
        OsString::from(map_rel_path),
    ];
    if let Some(gro) = override_gro {
        args.push(OsString::from("--override-gro"));
        args.push(gro.as_os_str().to_os_string());
    }
    args
}

/// Launches `map_rel_path` inside `opencityscape-engine`.
///
/// If the VFS contains staged overrides, they are exported to a temporary `.gro` archive
/// in the OS temp directory and passed via `--override-gro`.
pub fn launch_map_in_engine(
    game_dir: &Path,
    map_rel_path: &str,
    vfs: &AssetIndex,
) -> Result<String, String> {
    let bin = find_engine_binary();

    let temp_gro = if vfs.staged_count() > 0 {
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let gro_path =
            std::env::temp_dir().join(format!("opencityscape_preview_{pid}_{nanos}.gro"));
        vfs.export_override_gro(&gro_path)
            .map_err(|e| format!("failed to export staged preview override .gro: {e}"))?;
        Some(gro_path)
    } else {
        None
    };

    let args = build_engine_args(game_dir, map_rel_path, temp_gro.as_deref());
    Command::new(&bin).args(&args).spawn().map_err(|e| {
        format!(
            "failed to launch engine binary '{}': {e}. Place opencityscape-engine next to opencityscape-studio or on PATH.",
            bin.display()
        )
    })?;

    if let Some(gro) = temp_gro {
        Ok(format!(
            "Launched '{map_rel_path}' with {} ({} staged override(s) in {})",
            bin.display(),
            vfs.staged_count(),
            gro.display()
        ))
    } else {
        Ok(format!("Launched '{map_rel_path}' with {}", bin.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_engine_args_without_override() {
        let args = build_engine_args(Path::new("/games/cs"), "Worlds/Level1.wld", None);
        assert_eq!(
            args,
            vec![
                OsString::from("--data"),
                OsString::from("/games/cs"),
                OsString::from("--map"),
                OsString::from("Worlds/Level1.wld"),
            ]
        );
    }

    #[test]
    fn test_build_engine_args_with_override() {
        let args = build_engine_args(
            Path::new("/games/cs"),
            "Worlds/Level1.wld",
            Some(Path::new("/tmp/preview.gro")),
        );
        assert_eq!(
            args,
            vec![
                OsString::from("--data"),
                OsString::from("/games/cs"),
                OsString::from("--map"),
                OsString::from("Worlds/Level1.wld"),
                OsString::from("--override-gro"),
                OsString::from("/tmp/preview.gro"),
            ]
        );
    }

    #[test]
    fn test_find_engine_binary_non_empty() {
        let bin = find_engine_binary();
        assert!(!bin.as_os_str().is_empty());
    }
}
