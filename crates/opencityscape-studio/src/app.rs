use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};
use se1_import::mdl::{
    encode_manifest_to_v10, encode_static_v10, export_mdl_to_anim_dir, MdlEncodeOptions, MdlFile,
};
use se1_import::tex::{encode_png_to_v4, TexEncodeOptions};
use se1_import::wld::{apply_wld_json_patch, export_wld_to_json, WldFile};

use crate::inspectors::{draw_inspector, load_asset, write_rgba_png, InspectorAction, LoadedAsset};
use crate::vfs::{AssetIndex, AssetKind, FolderNode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterChip {
    All,
    Tex,
    Mdl,
    Wld,
    Staged,
}

impl FilterChip {
    fn label(self) -> &'static str {
        match self {
            FilterChip::All => "All",
            FilterChip::Tex => ".tex",
            FilterChip::Mdl => ".mdl",
            FilterChip::Wld => ".wld",
            FilterChip::Staged => "Staged",
        }
    }
}

pub struct StudioApp {
    vfs: AssetIndex,
    search: String,
    filter: FilterChip,
    selected: Option<String>,
    loaded: Option<LoadedAsset>,
    status: String,
    status_is_error: bool,
}

impl StudioApp {
    pub fn new(initial_game_dir: Option<PathBuf>) -> Self {
        let mut app = Self {
            vfs: AssetIndex::new(),
            search: String::new(),
            filter: FilterChip::All,
            selected: None,
            loaded: None,
            status: "Select a Carnivores: Cityscape install directory to begin.".to_string(),
            status_is_error: false,
        };
        if let Some(dir) = initial_game_dir {
            app.open_game_dir(&dir);
        }
        app
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status = msg.into();
        self.status_is_error = is_error;
    }

    fn open_game_dir(&mut self, dir: &Path) {
        match AssetIndex::load_from_game_dir(dir) {
            Ok(index) => {
                let count = index.entries.len();
                self.vfs = index;
                self.selected = None;
                self.loaded = None;
                self.set_status(
                    format!("Indexed {count} assets from {}", dir.display()),
                    false,
                );
            }
            Err(e) => {
                self.set_status(format!("Failed to open game directory: {e}"), true);
            }
        }
    }

    fn select_asset(&mut self, ctx: &egui::Context, rel_path: String) {
        match self.vfs.read_asset(&rel_path) {
            Ok((bytes, is_staged)) => {
                let kind = AssetKind::from_path(&rel_path);
                let loaded = load_asset(ctx, &self.vfs, &rel_path, kind, &bytes);
                let tag = if is_staged { " [staged]" } else { "" };
                self.set_status(
                    format!("Loaded {rel_path}{tag} ({} bytes)", bytes.len()),
                    false,
                );
                self.selected = Some(rel_path);
                self.loaded = Some(loaded);
            }
            Err(e) => {
                self.set_status(format!("Failed to read {rel_path}: {e}"), true);
            }
        }
    }

    fn handle_inspector_action(&mut self, ctx: &egui::Context, action: InspectorAction) {
        let Some(rel_path) = self.selected.clone() else {
            return;
        };
        let default_stem = Path::new(&rel_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("asset")
            .to_string();

        match action {
            InspectorAction::ExportPng => {
                let Some(LoadedAsset::Tex {
                    rgba: Some((w, h, pixels)),
                    ..
                }) = self.loaded.as_ref()
                else {
                    return;
                };
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("PNG Image", &["png"])
                    .set_file_name(format!("{default_stem}.png"))
                    .save_file()
                {
                    match write_rgba_png(&dest, *w, *h, pixels) {
                        Ok(()) => {
                            self.set_status(format!("Exported PNG to {}", dest.display()), false);
                        }
                        Err(e) => {
                            self.set_status(format!("PNG export failed: {e}"), true);
                        }
                    }
                }
            }
            InspectorAction::ReplaceFromPng => {
                if let Some(src) = rfd::FileDialog::new()
                    .add_filter("PNG Image", &["png"])
                    .pick_file()
                {
                    match fs::read(&src).map_err(|e| format!("read {}: {e}", src.display())) {
                        Ok(png_bytes) => {
                            match encode_png_to_v4(&png_bytes, TexEncodeOptions::default()) {
                                Ok(tex_bytes) => {
                                    let len = tex_bytes.len();
                                    self.vfs.stage_override(rel_path.clone(), tex_bytes);
                                    self.select_asset(ctx, rel_path.clone());
                                    self.set_status(
                                        format!("Staged {rel_path} from PNG ({len} bytes)"),
                                        false,
                                    );
                                }
                                Err(e) => {
                                    self.set_status(format!("TEX encode failed: {e}"), true);
                                }
                            }
                        }
                        Err(e) => self.set_status(e, true),
                    }
                }
            }
            InspectorAction::ExportObj => {
                let Some(LoadedAsset::Mdl { mdl, viewport }) = self.loaded.as_ref() else {
                    return;
                };
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("Wavefront OBJ", &["obj"])
                    .set_file_name(format!("{default_stem}.obj"))
                    .save_file()
                {
                    match mdl
                        .to_obj(viewport.mip_index, viewport.frame_index)
                        .map_err(|e| e.to_string())
                        .and_then(|obj| {
                            fs::write(&dest, obj)
                                .map_err(|e| format!("write {}: {e}", dest.display()))
                        }) {
                        Ok(()) => {
                            self.set_status(format!("Exported OBJ to {}", dest.display()), false);
                        }
                        Err(e) => self.set_status(format!("OBJ export failed: {e}"), true),
                    }
                }
            }
            InspectorAction::ExportAnimSequence => {
                let Some(LoadedAsset::Mdl { mdl, viewport }) = self.loaded.as_ref() else {
                    return;
                };
                if let Some(dest_dir) = rfd::FileDialog::new()
                    .set_title(format!("Export Animated Bundle ({default_stem})"))
                    .pick_folder()
                {
                    match export_mdl_to_anim_dir(mdl, viewport.mip_index, &dest_dir) {
                        Ok(manifest) => {
                            self.set_status(
                                format!(
                                    "Exported animated bundle ({} frames, {} anims) to {}",
                                    manifest.frames.len(),
                                    manifest.animations.len(),
                                    dest_dir.display()
                                ),
                                false,
                            );
                        }
                        Err(e) => {
                            self.set_status(format!("Animated bundle export failed: {e}"), true);
                        }
                    }
                }
            }
            InspectorAction::ReplaceFromObj => {
                let (mex_width, mex_height) = match self.loaded.as_ref() {
                    Some(LoadedAsset::Mdl { mdl, .. })
                        if mdl.mex_width > 0 && mdl.mex_height > 0 =>
                    {
                        (mdl.mex_width, mdl.mex_height)
                    }
                    _ => (256, 256),
                };
                if let Some(src) = rfd::FileDialog::new()
                    .add_filter("Wavefront OBJ", &["obj"])
                    .pick_file()
                {
                    match fs::read_to_string(&src)
                        .map_err(|e| format!("read {}: {e}", src.display()))
                    {
                        Ok(obj_text) => {
                            let opts = MdlEncodeOptions {
                                mex_width,
                                mex_height,
                                surface_name: "Default".to_string(),
                            };
                            match encode_static_v10(&obj_text, &opts) {
                                Ok(mdl_bytes) => {
                                    let len = mdl_bytes.len();
                                    self.vfs.stage_override(rel_path.clone(), mdl_bytes);
                                    self.select_asset(ctx, rel_path.clone());
                                    self.set_status(
                                        format!("Staged {rel_path} from OBJ ({len} bytes)"),
                                        false,
                                    );
                                }
                                Err(e) => {
                                    self.set_status(format!("MDL encode failed: {e}"), true);
                                }
                            }
                        }
                        Err(e) => self.set_status(e, true),
                    }
                }
            }
            InspectorAction::ReplaceFromAnimManifest => {
                if let Some(manifest_path) = rfd::FileDialog::new()
                    .add_filter("Anim Manifest (JSON)", &["json"])
                    .pick_file()
                {
                    let result = encode_manifest_to_v10(&manifest_path, None).and_then(|bytes| {
                        let parsed = MdlFile::parse(&bytes)?;
                        Ok((bytes, parsed))
                    });
                    match result {
                        Ok((mdl_bytes, parsed)) => {
                            let len = mdl_bytes.len();
                            let frames = parsed.frame_count;
                            let anims = parsed.anim.animations.len();
                            self.vfs.stage_override(rel_path.clone(), mdl_bytes);
                            self.select_asset(ctx, rel_path.clone());
                            self.set_status(
                                format!(
                                    "Staged {rel_path} from manifest ({len} bytes, {frames} frames, {anims} anims)"
                                ),
                                false,
                            );
                        }
                        Err(e) => {
                            self.set_status(format!("Animated MDL encode failed: {e}"), true);
                        }
                    }
                }
            }
            InspectorAction::StageWld => {
                let encode_result = match self.loaded.as_ref() {
                    Some(LoadedAsset::Wld(state)) => state.wld.encode().and_then(|bytes| {
                        WldFile::parse(&bytes)?;
                        Ok(bytes)
                    }),
                    _ => return,
                };
                match encode_result {
                    Ok(wld_bytes) => {
                        let len = wld_bytes.len();
                        self.vfs.stage_override(rel_path.clone(), wld_bytes);
                        if let Some(LoadedAsset::Wld(state)) = self.loaded.as_mut() {
                            state.dirty = false;
                        }
                        self.set_status(
                            format!("Staged {rel_path} ({len} bytes, verified round-trip)"),
                            false,
                        );
                    }
                    Err(e) => {
                        self.set_status(format!("WLD encode/verify failed: {e}"), true);
                    }
                }
            }
            InspectorAction::ExportWldJson => {
                let Some(LoadedAsset::Wld(state)) = self.loaded.as_ref() else {
                    return;
                };
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .set_file_name(format!("{default_stem}.json"))
                    .save_file()
                {
                    let json = export_wld_to_json(&state.wld);
                    match fs::write(&dest, json) {
                        Ok(()) => {
                            self.set_status(
                                format!("Exported WLD JSON to {}", dest.display()),
                                false,
                            );
                        }
                        Err(e) => {
                            self.set_status(format!("WLD JSON export failed: {e}"), true);
                        }
                    }
                }
            }
            InspectorAction::ExportWldObj => {
                let Some(LoadedAsset::Wld(state)) = self.loaded.as_ref() else {
                    return;
                };
                if let Some(dest) = rfd::FileDialog::new()
                    .add_filter("Wavefront OBJ", &["obj"])
                    .set_file_name(format!("{default_stem}.obj"))
                    .save_file()
                {
                    let obj = state.wld.to_obj();
                    match fs::write(&dest, obj) {
                        Ok(()) => {
                            self.set_status(
                                format!("Exported map OBJ to {}", dest.display()),
                                false,
                            );
                        }
                        Err(e) => {
                            self.set_status(format!("Map OBJ export failed: {e}"), true);
                        }
                    }
                }
            }
            InspectorAction::ApplyWldPatch => {
                let Some(LoadedAsset::Wld(state)) = self.loaded.as_ref() else {
                    return;
                };
                let base_wld = state.wld.clone();
                if let Some(src) = rfd::FileDialog::new()
                    .add_filter("JSON Patch", &["json"])
                    .pick_file()
                {
                    let result = fs::read_to_string(&src)
                        .map_err(|e| format!("read {}: {e}", src.display()))
                        .and_then(|json_str| {
                            let mut patched = base_wld;
                            let summary = apply_wld_json_patch(&mut patched, &json_str)
                                .map_err(|e| e.to_string())?;
                            let bytes = patched.encode().map_err(|e| e.to_string())?;
                            WldFile::parse(&bytes).map_err(|e| e.to_string())?;
                            Ok((bytes, summary))
                        });
                    match result {
                        Ok((wld_bytes, summary)) => {
                            let len = wld_bytes.len();
                            self.vfs.stage_override(rel_path.clone(), wld_bytes);
                            self.select_asset(ctx, rel_path.clone());
                            self.set_status(
                                format!(
                                    "Applied patch to {rel_path} ({len} bytes): world_updated={}, tex_swapped={}, modified={}, added={}, removed={}",
                                    summary.world_updated,
                                    summary.brush_textures_swapped,
                                    summary.entities_modified,
                                    summary.entities_added,
                                    summary.entities_removed
                                ),
                                false,
                            );
                        }
                        Err(e) => {
                            self.set_status(format!("WLD patch failed: {e}"), true);
                        }
                    }
                }
            }
            InspectorAction::RevertOverride => {
                if self.vfs.revert_override(&rel_path) {
                    self.select_asset(ctx, rel_path.clone());
                    self.set_status(format!("Reverted override for {rel_path}"), false);
                }
            }
        }
    }

    fn draw_folder_tree(
        ui: &mut egui::Ui,
        node: &FolderNode,
        prefix: &str,
        vfs: &AssetIndex,
        selected: Option<&str>,
        pending_select: &mut Option<String>,
    ) {
        for (dir_name, child) in &node.dirs {
            let id = if prefix.is_empty() {
                dir_name.clone()
            } else {
                format!("{prefix}/{dir_name}")
            };
            egui::CollapsingHeader::new(dir_name)
                .id_salt(&id)
                .default_open(prefix.is_empty())
                .show(ui, |ui| {
                    Self::draw_folder_tree(ui, child, &id, vfs, selected, pending_select);
                });
        }
        for full_path in &node.files {
            let file_name = full_path.rsplit('/').next().unwrap_or(full_path);
            let is_staged = vfs.is_staged(full_path);
            let label = if is_staged {
                format!("[M] {file_name}")
            } else {
                file_name.to_string()
            };
            let is_sel = selected == Some(full_path.as_str());
            let response = if is_staged {
                ui.selectable_label(
                    is_sel,
                    egui::RichText::new(label).color(Color32::from_rgb(240, 190, 70)),
                )
            } else {
                ui.selectable_label(is_sel, label)
            };
            if response.clicked() {
                *pending_select = Some(full_path.clone());
            }
        }
    }
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Top bar
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong("OpenCityscape Studio");
                ui.separator();
                if ui.button("Open Game Dir...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.open_game_dir(&dir);
                    }
                }
                if let Some(dir) = &self.vfs.game_dir {
                    ui.label(dir.display().to_string());
                } else {
                    ui.weak("No directory loaded");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let staged = self.vfs.staged_count();
                    let label = format!("Export Override .gro ({staged})...");
                    if ui
                        .add_enabled(staged > 0, egui::Button::new(label))
                        .clicked()
                    {
                        if let Some(dest) = rfd::FileDialog::new()
                            .add_filter("GRO Archive", &["gro"])
                            .set_file_name("mod_override.gro")
                            .save_file()
                        {
                            match self.vfs.export_override_gro(&dest) {
                                Ok(count) => {
                                    self.set_status(
                                        format!(
                                            "Exported {count} staged override(s) to {}",
                                            dest.display()
                                        ),
                                        false,
                                    );
                                }
                                Err(e) => {
                                    self.set_status(format!("GRO export failed: {e}"), true);
                                }
                            }
                        }
                    }
                });
            });
        });

        // Bottom status bar
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            let color = if self.status_is_error {
                Color32::LIGHT_RED
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(color, &self.status);
        });

        // Left asset browser panel
        let mut pending_select: Option<String> = None;
        egui::SidePanel::left("asset_browser")
            .resizable(true)
            .default_width(300.0)
            .min_width(220.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Search:");
                    ui.text_edit_singleline(&mut self.search);
                });
                ui.horizontal_wrapped(|ui| {
                    for chip in [
                        FilterChip::All,
                        FilterChip::Tex,
                        FilterChip::Mdl,
                        FilterChip::Wld,
                        FilterChip::Staged,
                    ] {
                        let active = self.filter == chip;
                        if ui.selectable_label(active, chip.label()).clicked() {
                            self.filter = chip;
                        }
                    }
                });
                ui.separator();

                let query = self.search.trim().to_ascii_lowercase();
                let filtered: Vec<&str> = self
                    .vfs
                    .entries
                    .iter()
                    .filter(|(path, entry)| {
                        let matches_kind = match self.filter {
                            FilterChip::All => true,
                            FilterChip::Tex => entry.kind == AssetKind::Tex,
                            FilterChip::Mdl => entry.kind == AssetKind::Mdl,
                            FilterChip::Wld => entry.kind == AssetKind::Wld,
                            FilterChip::Staged => self.vfs.is_staged(path),
                        };
                        if !matches_kind {
                            return false;
                        }
                        query.is_empty() || path.to_ascii_lowercase().contains(&query)
                    })
                    .map(|(path, _)| path.as_str())
                    .collect();

                ui.weak(format!("{} asset(s)", filtered.len()));
                let tree = FolderNode::build(filtered);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    Self::draw_folder_tree(
                        ui,
                        &tree,
                        "",
                        &self.vfs,
                        self.selected.as_deref(),
                        &mut pending_select,
                    );
                });
            });

        if let Some(path) = pending_select {
            self.select_asset(ctx, path);
        }

        // Main inspector panel
        let mut pending_action: Option<InspectorAction> = None;
        egui::CentralPanel::default().show(ctx, |ui| {
            if let (Some(rel_path), Some(loaded)) = (self.selected.as_deref(), self.loaded.as_mut())
            {
                let is_staged = self.vfs.is_staged(rel_path);
                pending_action = draw_inspector(ui, rel_path, is_staged, loaded);
            } else {
                ui.centered_and_justified(|ui| {
                    ui.weak("Select a .tex, .mdl, or .wld asset from the left panel.");
                });
            }
        });

        if let Some(action) = pending_action {
            self.handle_inspector_action(ctx, action);
        }
    }
}
