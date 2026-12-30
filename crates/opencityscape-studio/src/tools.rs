use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};
use se1_import::gro::{normalize_gro_path, pack_override, GroCompression, GroPackOptions};
use se1_import::mdl::{
    encode_manifest_to_v10, encode_static_v10, export_mdl_to_anim_dir, MdlEncodeOptions, MdlFile,
};
use se1_import::tex::{encode_png_to_v4, TexEncodeOptions, TexFile};
use se1_import::wld::WldFile;

use crate::inspectors::write_rgba_png;

/// Suggests a default virtual filesystem path based on file extension.
pub fn suggest_vfs_path(file_name: &str) -> String {
    let base = Path::new(file_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(file_name);
    let ext = Path::new(base)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("tex") => format!("Textures/{base}"),
        Some("mdl") => format!("Models/{base}"),
        Some("wld") => format!("Worlds/{base}"),
        Some("wav") | Some("ogg") => format!("Sounds/{base}"),
        _ => base.to_string(),
    }
}

/// Recursively packs all non-`.gro` files under `input_dir` into a PKZIP `.gro` archive.
/// Returns the number of packed files.
pub fn pack_folder_to_gro(
    input_dir: &Path,
    output_gro: &Path,
    store_uncompressed: bool,
) -> Result<usize, String> {
    if !input_dir.is_dir() {
        return Err(format!(
            "input folder does not exist: {}",
            input_dir.display()
        ));
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    collect_files_for_gro(input_dir, input_dir, &mut files)?;

    let opts = GroPackOptions {
        compression: if store_uncompressed {
            GroCompression::Stored
        } else {
            GroCompression::Deflated
        },
        ..Default::default()
    };
    let count = files.len();
    let gro_bytes = pack_override(files.iter().map(|(k, v)| (k.as_str(), v.as_slice())), opts)
        .map_err(|e| e.to_string())?;

    if let Some(parent) = output_gro.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    fs::write(output_gro, gro_bytes).map_err(|e| format!("write {}: {e}", output_gro.display()))?;
    Ok(count)
}

fn collect_files_for_gro(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_for_gro(root, &path, out)?;
        } else if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("gro") {
                    continue;
                }
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("strip_prefix {}: {e}", path.display()))?;
            let raw_rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let normalized = normalize_gro_path(&raw_rel).map_err(|e| e.to_string())?;
            let bytes = fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            out.push((normalized, bytes));
        }
    }
    Ok(())
}

/// Standalone format converter window (works without opening a game directory).
pub struct ToolsWindow {
    pub open: bool,
    pub prefer_32bit: bool,
    pub include_default_anim: bool,
    pub mex_width: i32,
    pub mex_height: i32,
    pub surface_name: String,
    pub anim_mex_override_enabled: bool,
    pub anim_mex_width: i32,
    pub anim_mex_height: i32,
    pub status: Option<Result<String, String>>,
}

impl Default for ToolsWindow {
    fn default() -> Self {
        Self {
            open: false,
            prefer_32bit: true,
            include_default_anim: true,
            mex_width: 256,
            mex_height: 256,
            surface_name: "Default".to_string(),
            anim_mex_override_enabled: false,
            anim_mex_width: 256,
            anim_mex_height: 256,
            status: None,
        }
    }
}

impl ToolsWindow {
    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        egui::Window::new("Asset Converters")
            .open(&mut open)
            .resizable(true)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label("Standalone Serious Engine 1 converters (no game folder required).");
                ui.separator();

                // PNG -> .tex
                ui.strong("Textures");
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.prefer_32bit, "Prefer 32-bit");
                    ui.checkbox(&mut self.include_default_anim, "Include default anim");
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("PNG -> .tex...").clicked() {
                        self.status = Some(self.convert_png_to_tex());
                    }
                    if ui.button(".tex -> PNG...").clicked() {
                        self.status = Some(self.convert_tex_to_png());
                    }
                });
                ui.separator();

                // Static OBJ <-> .mdl
                ui.strong("Static Models");
                ui.horizontal_wrapped(|ui| {
                    ui.label("Mex Width:");
                    ui.add(egui::DragValue::new(&mut self.mex_width).range(1..=4096));
                    ui.label("Mex Height:");
                    ui.add(egui::DragValue::new(&mut self.mex_height).range(1..=4096));
                });
                ui.horizontal(|ui| {
                    ui.label("Surface Name:");
                    ui.add(egui::TextEdit::singleline(&mut self.surface_name).desired_width(180.0));
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Static OBJ -> .mdl...").clicked() {
                        self.status = Some(self.convert_obj_to_mdl());
                    }
                    if ui.button(".mdl -> OBJ...").clicked() {
                        self.status = Some(self.convert_mdl_to_obj());
                    }
                });
                ui.separator();

                // Animated bundle <-> .mdl
                ui.strong("Animated Models");
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.anim_mex_override_enabled, "Override Mex size");
                    if self.anim_mex_override_enabled {
                        ui.label("W:");
                        ui.add(egui::DragValue::new(&mut self.anim_mex_width).range(1..=4096));
                        ui.label("H:");
                        ui.add(egui::DragValue::new(&mut self.anim_mex_height).range(1..=4096));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Anim Bundle (manifest.json) -> .mdl...")
                        .clicked()
                    {
                        self.status = Some(self.convert_manifest_to_mdl());
                    }
                    if ui.button(".mdl -> Anim Bundle (folder)...").clicked() {
                        self.status = Some(self.convert_mdl_to_anim_dir());
                    }
                });
                ui.separator();

                // Worlds
                ui.strong("Worlds");
                if ui.button(".wld -> OBJ...").clicked() {
                    self.status = Some(self.convert_wld_to_obj());
                }

                if let Some(status) = &self.status {
                    ui.separator();
                    match status {
                        Ok(msg) => ui.colored_label(Color32::from_rgb(120, 210, 120), msg),
                        Err(err) => ui.colored_label(Color32::LIGHT_RED, err),
                    };
                }
            });
        self.open = open;
    }

    fn convert_png_to_tex(&self) -> Result<String, String> {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let default_name = input
            .with_extension("tex")
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output.tex".to_string());
        let Some(output) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("SE1 Texture", &["tex"])
            .save_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let png_bytes = fs::read(&input).map_err(|e| format!("read {}: {e}", input.display()))?;
        let opts = TexEncodeOptions {
            prefer_32bit: self.prefer_32bit,
            include_default_anim: self.include_default_anim,
        };
        let tex_bytes = encode_png_to_v4(&png_bytes, opts).map_err(|e| e.to_string())?;
        fs::write(&output, tex_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;
        Ok(format!(
            "Converted {} -> {}",
            input.display(),
            output.display()
        ))
    }

    fn convert_tex_to_png(&self) -> Result<String, String> {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("SE1 Texture", &["tex"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let default_name = input
            .with_extension("png")
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output.png".to_string());
        let Some(output) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("PNG image", &["png"])
            .save_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let bytes = fs::read(&input).map_err(|e| format!("read {}: {e}", input.display()))?;
        let tex = TexFile::parse(&bytes).map_err(|e| e.to_string())?;
        let (w, h, rgba) = tex
            .decode_mip0_rgba(0)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "texture has no static mip0 pixel data".to_string())?;
        write_rgba_png(&output, w, h, &rgba)?;
        Ok(format!(
            "Exported {} -> {}",
            input.display(),
            output.display()
        ))
    }

    fn convert_obj_to_mdl(&self) -> Result<String, String> {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("Wavefront OBJ", &["obj"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let default_name = input
            .with_extension("mdl")
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output.mdl".to_string());
        let Some(output) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("SE1 Model", &["mdl"])
            .save_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let obj_text =
            fs::read_to_string(&input).map_err(|e| format!("read {}: {e}", input.display()))?;
        let opts = MdlEncodeOptions {
            mex_width: self.mex_width.max(1),
            mex_height: self.mex_height.max(1),
            surface_name: if self.surface_name.trim().is_empty() {
                "Default".to_string()
            } else {
                self.surface_name.trim().to_string()
            },
        };
        let mdl_bytes = encode_static_v10(&obj_text, &opts).map_err(|e| e.to_string())?;
        fs::write(&output, mdl_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;
        Ok(format!(
            "Converted {} -> {}",
            input.display(),
            output.display()
        ))
    }

    fn convert_mdl_to_obj(&self) -> Result<String, String> {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("SE1 Model", &["mdl"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let default_name = input
            .with_extension("obj")
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output.obj".to_string());
        let Some(output) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("Wavefront OBJ", &["obj"])
            .save_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let bytes = fs::read(&input).map_err(|e| format!("read {}: {e}", input.display()))?;
        let mdl = MdlFile::parse(&bytes).map_err(|e| e.to_string())?;
        let obj = mdl.to_obj(0, 0).map_err(|e| e.to_string())?;
        fs::write(&output, obj).map_err(|e| format!("write {}: {e}", output.display()))?;
        Ok(format!(
            "Exported {} -> {}",
            input.display(),
            output.display()
        ))
    }

    fn convert_manifest_to_mdl(&self) -> Result<String, String> {
        let Some(manifest_path) = rfd::FileDialog::new()
            .add_filter("Animation manifest", &["json"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let Some(output) = rfd::FileDialog::new()
            .set_file_name("output.mdl")
            .add_filter("SE1 Model", &["mdl"])
            .save_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let mex_override = if self.anim_mex_override_enabled {
            Some((self.anim_mex_width.max(1), self.anim_mex_height.max(1)))
        } else {
            None
        };
        let mdl_bytes =
            encode_manifest_to_v10(&manifest_path, mex_override).map_err(|e| e.to_string())?;
        fs::write(&output, mdl_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;
        Ok(format!(
            "Converted {} -> {}",
            manifest_path.display(),
            output.display()
        ))
    }

    fn convert_mdl_to_anim_dir(&self) -> Result<String, String> {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("SE1 Model", &["mdl"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let Some(out_dir) = rfd::FileDialog::new().pick_folder() else {
            return Ok("Cancelled.".to_string());
        };
        let bytes = fs::read(&input).map_err(|e| format!("read {}: {e}", input.display()))?;
        let mdl = MdlFile::parse(&bytes).map_err(|e| e.to_string())?;
        let manifest = export_mdl_to_anim_dir(&mdl, 0, &out_dir).map_err(|e| e.to_string())?;
        Ok(format!(
            "Exported {} ({} frame(s)) -> {}",
            input.display(),
            manifest.frames.len(),
            out_dir.display()
        ))
    }

    fn convert_wld_to_obj(&self) -> Result<String, String> {
        let Some(input) = rfd::FileDialog::new()
            .add_filter("SE1 World", &["wld"])
            .pick_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let default_name = input
            .with_extension("obj")
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "world.obj".to_string());
        let Some(output) = rfd::FileDialog::new()
            .set_file_name(default_name)
            .add_filter("Wavefront OBJ", &["obj"])
            .save_file()
        else {
            return Ok("Cancelled.".to_string());
        };
        let bytes = fs::read(&input).map_err(|e| format!("read {}: {e}", input.display()))?;
        let wld = WldFile::parse(&bytes).map_err(|e| e.to_string())?;
        let obj = wld.to_obj();
        fs::write(&output, obj).map_err(|e| format!("write {}: {e}", output.display()))?;
        Ok(format!(
            "Exported {} -> {}",
            input.display(),
            output.display()
        ))
    }
}

/// Modal dialog for staging a brand-new local file into the VFS at a chosen path.
#[derive(Default)]
pub struct AddAssetDialog {
    pub open: bool,
    source_path: Option<PathBuf>,
    target_vfs_path: String,
    error: Option<String>,
}

impl AddAssetDialog {
    /// Opens the OS file picker and, if a file is selected, opens the modal with a suggested path.
    pub fn open_picker(&mut self) {
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.target_vfs_path = suggest_vfs_path(&file_name);
            self.source_path = Some(path);
            self.error = None;
            self.open = true;
        }
    }

    pub fn show(&mut self, ctx: &egui::Context) -> Option<(String, Vec<u8>)> {
        if !self.open {
            return None;
        }
        let mut result = None;
        let mut close = false;
        let mut open = self.open;

        egui::Window::new("Add New Asset to Override")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Source file:");
                    if let Some(src) = &self.source_path {
                        ui.monospace(src.display().to_string());
                    } else {
                        ui.weak("(none)");
                    }
                });
                if ui.button("Choose Different File...").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        let file_name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        self.target_vfs_path = suggest_vfs_path(&file_name);
                        self.source_path = Some(path);
                        self.error = None;
                    }
                }
                ui.add_space(4.0);
                ui.label("Target VFS Path:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.target_vfs_path)
                        .desired_width(390.0)
                        .font(egui::TextStyle::Monospace),
                );
                if let Some(err) = &self.error {
                    ui.colored_label(Color32::LIGHT_RED, err);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Add to Staged Overrides").clicked() {
                        let Some(src) = self.source_path.as_ref() else {
                            self.error = Some("Select a source file first.".to_string());
                            return;
                        };
                        match normalize_gro_path(&self.target_vfs_path) {
                            Ok(normalized) => match fs::read(src) {
                                Ok(bytes) => {
                                    result = Some((normalized, bytes));
                                    close = true;
                                }
                                Err(e) => {
                                    self.error = Some(format!("read {}: {e}", src.display()));
                                }
                            },
                            Err(e) => {
                                self.error = Some(e.to_string());
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        self.open = open && !close;
        result
    }
}

/// Modal dialog for packing an arbitrary folder into a `.gro` override archive.
#[derive(Default)]
pub struct PackFolderDialog {
    pub open: bool,
    source_dir: Option<PathBuf>,
    store_uncompressed: bool,
    error: Option<String>,
}

impl PackFolderDialog {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Result<(usize, PathBuf), String>> {
        if !self.open {
            return None;
        }
        let mut result = None;
        let mut close = false;
        let mut open = self.open;

        egui::Window::new("Pack Folder to .gro")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Source folder:");
                    if let Some(dir) = &self.source_dir {
                        ui.monospace(dir.display().to_string());
                    } else {
                        ui.weak("(none selected)");
                    }
                });
                if ui.button("Choose Folder...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.source_dir = Some(dir);
                        self.error = None;
                    }
                }
                ui.checkbox(&mut self.store_uncompressed, "Uncompressed (--store)");
                if let Some(err) = &self.error {
                    ui.colored_label(Color32::LIGHT_RED, err);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.source_dir.is_some(),
                            egui::Button::new("Pack to .gro..."),
                        )
                        .clicked()
                    {
                        if let Some(input_dir) = &self.source_dir {
                            if let Some(output_gro) = rfd::FileDialog::new()
                                .set_file_name("mod_override.gro")
                                .add_filter("Serious Engine GRO", &["gro"])
                                .save_file()
                            {
                                let res = pack_folder_to_gro(
                                    input_dir,
                                    &output_gro,
                                    self.store_uncompressed,
                                )
                                .map(|count| (count, output_gro));
                                result = Some(res);
                                close = true;
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            });

        self.open = open && !close;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ocs_studio_tools_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn test_suggest_vfs_path() {
        assert_eq!(suggest_vfs_path("Brick.tex"), "Textures/Brick.tex");
        assert_eq!(suggest_vfs_path("Crate.MDL"), "Models/Crate.MDL");
        assert_eq!(suggest_vfs_path("Level1.wld"), "Worlds/Level1.wld");
        assert_eq!(suggest_vfs_path("Roar.wav"), "Sounds/Roar.wav");
        assert_eq!(suggest_vfs_path("Music.ogg"), "Sounds/Music.ogg");
        assert_eq!(suggest_vfs_path("readme.txt"), "readme.txt");
    }

    #[test]
    fn test_pack_folder_to_gro_deflated_and_stored() {
        let dir = make_temp_dir("pack");
        let src = dir.join("src");
        fs::create_dir_all(src.join("Textures")).unwrap();
        fs::create_dir_all(src.join("Models")).unwrap();
        fs::write(src.join("Textures/A.tex"), b"texture_payload_123456").unwrap();
        fs::write(src.join("Models/B.mdl"), b"model_payload_abcdef").unwrap();
        // Existing .gro files must be skipped.
        fs::write(src.join("skip_me.gro"), b"ignored").unwrap();

        for store in [false, true] {
            let out = dir.join(if store { "stored.gro" } else { "deflated.gro" });
            let count = pack_folder_to_gro(&src, &out, store).unwrap();
            assert_eq!(count, 2);

            let file = fs::File::open(&out).unwrap();
            let mut archive = zip::ZipArchive::new(file).unwrap();
            let mut tex = Vec::new();
            archive
                .by_name("Textures/A.tex")
                .unwrap()
                .read_to_end(&mut tex)
                .unwrap();
            assert_eq!(tex, b"texture_payload_123456");

            let entry = archive.by_name("Models/B.mdl").unwrap();
            let comp = entry.compression();
            drop(entry);
            if store {
                assert_eq!(comp, zip::CompressionMethod::Stored);
            } else {
                assert_eq!(comp, zip::CompressionMethod::Deflated);
            }
            assert!(archive.by_name("skip_me.gro").is_err());
        }

        let _ = fs::remove_dir_all(&dir);
    }
}
