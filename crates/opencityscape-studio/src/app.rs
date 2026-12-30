use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32};
use se1_import::gro::{GroCompression, GroPackOptions};
use se1_import::mdl::{
    encode_manifest_to_v10, encode_static_v10, export_mdl_to_anim_dir, MdlEncodeOptions, MdlFile,
};
use se1_import::tex::{encode_png_to_v4, TexEncodeOptions};
use se1_import::wld::{apply_wld_json_patch, export_wld_to_json, WldFile};

use crate::config::StudioConfig;
use crate::engine_launch::launch_map_in_engine;
use crate::inspectors::{draw_inspector, load_asset, write_rgba_png, InspectorAction, LoadedAsset};
use crate::tools::{AddAssetDialog, PackFolderDialog, ToolsWindow};
use crate::vfs::{AssetIndex, AssetKind, FolderNode};

enum PendingConfirm {
    SwitchDirtyWld {
        target_path: String,
    },
    RevertAllStaged {
        count: usize,
    },
    CloseApp {
        dirty_wld: bool,
        staged_count: usize,
    },
}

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
    store_uncompressed: bool,
    tools_window: ToolsWindow,
    add_asset_dialog: AddAssetDialog,
    pack_folder_dialog: PackFolderDialog,
    pending_confirm: Option<PendingConfirm>,
    allow_close: bool,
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
            store_uncompressed: false,
            tools_window: ToolsWindow::default(),
            add_asset_dialog: AddAssetDialog::default(),
            pack_folder_dialog: PackFolderDialog::default(),
            pending_confirm: None,
            allow_close: false,
        };
        if let Some(dir) = initial_game_dir {
            app.open_game_dir(&dir);
        } else if let Some(dir) = StudioConfig::load().last_game_dir {
            if dir.is_dir() {
                app.open_game_dir(&dir);
            }
        }
        app
    }

    fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status = msg.into();
        self.status_is_error = is_error;
    }

    fn is_wld_dirty(&self) -> bool {
        matches!(self.loaded.as_ref(), Some(LoadedAsset::Wld(state)) if state.dirty)
    }

    fn open_game_dir(&mut self, dir: &Path) {
        match AssetIndex::load_from_game_dir(dir) {
            Ok(index) => {
                let count = index.entries.len();
                self.vfs = index;
                self.selected = None;
                self.loaded = None;
                let cfg = StudioConfig {
                    last_game_dir: Some(dir.to_path_buf()),
                };
                cfg.save();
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

    fn stage_current_wld(&mut self, rel_path: &str) -> Result<usize, String> {
        let wld_bytes = match self.loaded.as_ref() {
            Some(LoadedAsset::Wld(state)) => state
                .wld
                .encode()
                .and_then(|bytes| {
                    WldFile::parse(&bytes)?;
                    Ok(bytes)
                })
                .map_err(|e| format!("WLD encode/verify failed: {e}"))?,
            _ => return Err("No .wld asset is currently loaded.".to_string()),
        };
        let len = wld_bytes.len();
        self.vfs.stage_override(rel_path.to_string(), wld_bytes);
        if let Some(LoadedAsset::Wld(state)) = self.loaded.as_mut() {
            state.dirty = false;
        }
        Ok(len)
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
            InspectorAction::StageWld => match self.stage_current_wld(&rel_path) {
                Ok(len) => {
                    self.set_status(
                        format!("Staged {rel_path} ({len} bytes, verified round-trip)"),
                        false,
                    );
                }
                Err(e) => {
                    self.set_status(e, true);
                }
            },
            InspectorAction::PlayInEngine => {
                let Some(game_dir) = self.vfs.game_dir.clone() else {
                    self.set_status("Open a game directory before launching the engine.", true);
                    return;
                };
                let mut auto_staged = false;
                if self.is_wld_dirty() {
                    if let Err(e) = self.stage_current_wld(&rel_path) {
                        self.set_status(e, true);
                        return;
                    }
                    auto_staged = true;
                }
                match launch_map_in_engine(&game_dir, &rel_path, &self.vfs) {
                    Ok(msg) => {
                        let suffix = if auto_staged {
                            " (auto-staged unsaved .wld edits)"
                        } else {
                            ""
                        };
                        self.set_status(format!("{msg}{suffix}"), false);
                    }
                    Err(e) => {
                        self.set_status(format!("Engine launch failed: {e}"), true);
                    }
                }
            }
            InspectorAction::RefreshWldPreview => {
                if let Some(LoadedAsset::Wld(state)) = self.loaded.as_mut() {
                    state.refresh_preview(ctx, &self.vfs);
                }
            }
            InspectorAction::ExportRaw => match self.vfs.read_asset(&rel_path) {
                Ok((bytes, _)) => {
                    let default_name = Path::new(&rel_path)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("asset.bin");
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_file_name(default_name)
                        .save_file()
                    {
                        match fs::write(&dest, bytes) {
                            Ok(()) => {
                                self.set_status(
                                    format!("Exported raw asset to {}", dest.display()),
                                    false,
                                );
                            }
                            Err(e) => {
                                self.set_status(format!("Raw export failed: {e}"), true);
                            }
                        }
                    }
                }
                Err(e) => self.set_status(format!("Failed to read {rel_path}: {e}"), true),
            },
            InspectorAction::ReplaceRaw => {
                if let Some(src) = rfd::FileDialog::new().pick_file() {
                    match fs::read(&src).map_err(|e| format!("read {}: {e}", src.display())) {
                        Ok(bytes) => {
                            let len = bytes.len();
                            self.vfs.stage_override(rel_path.clone(), bytes);
                            self.select_asset(ctx, rel_path.clone());
                            self.set_status(
                                format!("Staged {rel_path} from {} ({len} bytes)", src.display()),
                                false,
                            );
                        }
                        Err(e) => self.set_status(e, true),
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
                    if self.vfs.entries.contains_key(&rel_path) {
                        self.select_asset(ctx, rel_path.clone());
                    } else {
                        self.selected = None;
                        self.loaded = None;
                    }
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

    fn draw_pending_confirm(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_confirm.take() else {
            return;
        };
        let mut keep = Some(pending);

        let (title, body) = match keep.as_ref().unwrap() {
            PendingConfirm::SwitchDirtyWld { .. } => (
                "Unsaved World Edits",
                "The current .wld has unstaged edits. Stage them before switching?",
            ),
            PendingConfirm::RevertAllStaged { .. } => (
                "Revert All Staged Overrides",
                "Discard all staged overrides in memory? Retail files on disk are untouched.",
            ),
            PendingConfirm::CloseApp { .. } => (
                "Unsaved Changes",
                "You have unsaved work that will be lost if you close OpenCityscape Studio.",
            ),
        };

        let mut open = true;
        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(body);
                if let Some(PendingConfirm::RevertAllStaged { count }) = keep.as_ref() {
                    ui.weak(format!("{count} staged override(s) will be cleared."));
                } else if let Some(PendingConfirm::CloseApp {
                    dirty_wld,
                    staged_count,
                }) = keep.as_ref()
                {
                    if *dirty_wld {
                        ui.colored_label(
                            Color32::from_rgb(240, 190, 70),
                            "• Current .wld has unstaged edits",
                        );
                    }
                    if *staged_count > 0 {
                        ui.colored_label(
                            Color32::from_rgb(240, 190, 70),
                            format!("• {staged_count} staged override(s) not exported to a .gro"),
                        );
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| match keep.as_ref() {
                    Some(PendingConfirm::SwitchDirtyWld { target_path }) => {
                        let target = target_path.clone();
                        if ui.button("Stage & Switch").clicked() {
                            let cur_path = self.selected.clone();
                            let stage_res = cur_path
                                .as_deref()
                                .map(|p| self.stage_current_wld(p))
                                .unwrap_or(Ok(0));
                            match stage_res {
                                Ok(_) => {
                                    self.select_asset(ctx, target.clone());
                                    keep = None;
                                }
                                Err(e) => {
                                    self.set_status(e, true);
                                    keep = None;
                                }
                            }
                        }
                        if ui.button("Discard & Switch").clicked() {
                            self.select_asset(ctx, target);
                            keep = None;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = None;
                        }
                    }
                    Some(PendingConfirm::RevertAllStaged { .. }) => {
                        if ui.button("Revert All").clicked() {
                            let count = self.vfs.revert_all_overrides();
                            if let Some(sel) = self.selected.clone() {
                                if self.vfs.entries.contains_key(&sel) {
                                    self.select_asset(ctx, sel);
                                } else {
                                    self.selected = None;
                                    self.loaded = None;
                                }
                            }
                            self.set_status(format!("Reverted {count} staged override(s)"), false);
                            keep = None;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = None;
                        }
                    }
                    Some(PendingConfirm::CloseApp { .. }) => {
                        if ui.button("Close Anyway").clicked() {
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            keep = None;
                        }
                        if ui.button("Cancel").clicked() {
                            keep = None;
                        }
                    }
                    None => {}
                });
            });

        if open {
            self.pending_confirm = keep;
        }
    }
}

impl eframe::App for StudioApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Window close guard for dirty .wld or unexported staged overrides.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            let dirty_wld = self.is_wld_dirty();
            let staged_count = self.vfs.staged_count();
            if dirty_wld || staged_count > 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.pending_confirm = Some(PendingConfirm::CloseApp {
                    dirty_wld,
                    staged_count,
                });
            }
        }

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
                ui.menu_button("Mod", |ui| {
                    if ui.button("Add New Asset...").clicked() {
                        self.add_asset_dialog.open_picker();
                        ui.close_menu();
                    }
                    if ui.button("Import Override .gro...").clicked() {
                        ui.close_menu();
                        if let Some(gro_path) = rfd::FileDialog::new()
                            .add_filter("GRO Archive", &["gro"])
                            .pick_file()
                        {
                            match self.vfs.import_override_gro(&gro_path) {
                                Ok(count) => {
                                    if let Some(sel) = self.selected.clone() {
                                        if self.vfs.is_staged(&sel) {
                                            self.select_asset(ctx, sel);
                                        }
                                    }
                                    self.set_status(
                                        format!(
                                            "Imported {count} override(s) from {}",
                                            gro_path.display()
                                        ),
                                        false,
                                    );
                                }
                                Err(e) => {
                                    self.set_status(format!("GRO import failed: {e}"), true);
                                }
                            }
                        }
                    }
                    if ui.button("Pack Folder into Override .gro...").clicked() {
                        self.pack_folder_dialog.open = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    let staged = self.vfs.staged_count();
                    if ui
                        .add_enabled(
                            staged > 0,
                            egui::Button::new(format!("Revert All Staged ({staged})...")),
                        )
                        .clicked()
                    {
                        self.pending_confirm =
                            Some(PendingConfirm::RevertAllStaged { count: staged });
                        ui.close_menu();
                    }
                });
                ui.menu_button("Tools", |ui| {
                    if ui.button("Standalone Converter...").clicked() {
                        self.tools_window.open = true;
                        ui.close_menu();
                    }
                });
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
                            let opts = GroPackOptions {
                                compression: if self.store_uncompressed {
                                    GroCompression::Stored
                                } else {
                                    GroCompression::Deflated
                                },
                                ..Default::default()
                            };
                            match self.vfs.export_override_gro_with_options(&dest, opts) {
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
                    ui.checkbox(&mut self.store_uncompressed, "Store")
                        .on_hover_text("Export .gro uncompressed (--store)");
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
                let visible = self.vfs.visible_entries();
                let filtered: Vec<&str> = visible
                    .iter()
                    .filter(|(path, kind)| {
                        let matches_kind = match self.filter {
                            FilterChip::All => true,
                            FilterChip::Tex => *kind == AssetKind::Tex,
                            FilterChip::Mdl => *kind == AssetKind::Mdl,
                            FilterChip::Wld => *kind == AssetKind::Wld,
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
            let switching_same = self.selected.as_deref() == Some(path.as_str());
            if !switching_same && self.is_wld_dirty() {
                self.pending_confirm = Some(PendingConfirm::SwitchDirtyWld { target_path: path });
            } else {
                self.select_asset(ctx, path);
            }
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

        // Secondary windows & modal dialogs
        self.tools_window.show(ctx);
        if let Some((raw_path, bytes)) = self.add_asset_dialog.show(ctx) {
            match self.vfs.stage_new_asset(&raw_path, bytes) {
                Ok(rel_path) => {
                    self.select_asset(ctx, rel_path.clone());
                    self.set_status(format!("Added new staged asset: {rel_path}"), false);
                }
                Err(e) => {
                    self.set_status(format!("Add asset failed: {e}"), true);
                }
            }
        }
        if let Some(res) = self.pack_folder_dialog.show(ctx) {
            match res {
                Ok((count, out_path)) => {
                    self.set_status(
                        format!("Packed {count} file(s) into {}", out_path.display()),
                        false,
                    );
                }
                Err(e) => {
                    self.set_status(format!("Folder pack failed: {e}"), true);
                }
            }
        }
        self.draw_pending_confirm(ctx);
    }
}
