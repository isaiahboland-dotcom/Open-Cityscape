use std::collections::BTreeMap;
use std::fs::File;
use std::path::Path;

use eframe::egui::{self, Color32, ColorImage, Rect, TextureOptions, Vec2};
use se1_import::mdl::MdlFile;
use se1_import::tex::TexFile;
use se1_import::wld::{WldFile, WldStats};

use crate::mdl_viewport::{draw_mdl_viewport, MdlViewportState};
use crate::vfs::AssetKind;

/// Parsed asset held for the currently selected virtual path.
pub enum LoadedAsset {
    Tex {
        tex: TexFile,
        rgba: Option<(u32, u32, Vec<u8>)>,
        texture_handle: Option<egui::TextureHandle>,
        zoom: f32,
    },
    Mdl {
        mdl: MdlFile,
        viewport: MdlViewportState,
    },
    Wld {
        wld: WldFile,
        stats: WldStats,
        class_counts: Vec<(String, usize)>,
        entity_search: String,
    },
    Other {
        size: usize,
    },
    Error(String),
}

/// Actions emitted by the inspector panel to be handled by the app shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorAction {
    ExportPng,
    ReplaceFromPng,
    ExportObj,
    ExportAnimSequence,
    ReplaceFromObj,
    ReplaceFromAnimManifest,
    RevertOverride,
}

/// Parses raw asset bytes into a [`LoadedAsset`] for display.
pub fn load_asset(
    ctx: &egui::Context,
    rel_path: &str,
    kind: AssetKind,
    bytes: &[u8],
) -> LoadedAsset {
    match kind {
        AssetKind::Tex => match TexFile::parse(bytes) {
            Ok(tex) => {
                let rgba = match tex.decode_mip0_rgba(0) {
                    Ok(img) => img,
                    Err(e) => return LoadedAsset::Error(format!("TEX decode failed: {e}")),
                };
                let texture_handle = rgba.as_ref().map(|(w, h, pixels)| {
                    let image =
                        ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], pixels);
                    ctx.load_texture(rel_path, image, TextureOptions::NEAREST)
                });
                LoadedAsset::Tex {
                    tex,
                    rgba,
                    texture_handle,
                    zoom: 1.0,
                }
            }
            Err(e) => LoadedAsset::Error(format!("TEX parse failed: {e}")),
        },
        AssetKind::Mdl => match MdlFile::parse(bytes) {
            Ok(mdl) => {
                let mut viewport = MdlViewportState::default();
                viewport.sync_frame_from_anim(&mdl);
                LoadedAsset::Mdl { mdl, viewport }
            }
            Err(e) => LoadedAsset::Error(format!("MDL parse failed: {e}")),
        },
        AssetKind::Wld => match WldFile::parse(bytes) {
            Ok(wld) => {
                let stats = wld.stats();
                let mut counts: BTreeMap<String, usize> = BTreeMap::new();
                for ent in &wld.entities {
                    *counts.entry(ent.class_file.clone()).or_default() += 1;
                }
                let mut class_counts: Vec<(String, usize)> = counts.into_iter().collect();
                class_counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                LoadedAsset::Wld {
                    wld,
                    stats,
                    class_counts,
                    entity_search: String::new(),
                }
            }
            Err(e) => LoadedAsset::Error(format!("WLD parse failed: {e}")),
        },
        AssetKind::Other => LoadedAsset::Other { size: bytes.len() },
    }
}

/// Writes an RGBA8 buffer to a PNG file.
pub fn write_rgba_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(file, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("png header {}: {e}", path.display()))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("png write {}: {e}", path.display()))?;
    Ok(())
}

fn draw_checkerboard(painter: &egui::Painter, rect: Rect, tile: f32) {
    let dark = Color32::from_rgb(56, 56, 56);
    let light = Color32::from_rgb(86, 86, 86);
    let cols = (rect.width() / tile).ceil() as i32;
    let rows = (rect.height() / tile).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            let x0 = rect.min.x + c as f32 * tile;
            let y0 = rect.min.y + r as f32 * tile;
            let x1 = (x0 + tile).min(rect.max.x);
            let y1 = (y0 + tile).min(rect.max.y);
            let color = if (r + c) % 2 == 0 { light } else { dark };
            painter.rect_filled(
                Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1)),
                0.0,
                color,
            );
        }
    }
}

/// Renders the main inspector panel for the selected asset.
pub fn draw_inspector(
    ui: &mut egui::Ui,
    rel_path: &str,
    is_staged: bool,
    asset: &mut LoadedAsset,
) -> Option<InspectorAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.heading(rel_path);
        if is_staged {
            ui.colored_label(Color32::from_rgb(240, 190, 70), "[STAGED OVERRIDE]");
        }
    });
    ui.separator();

    match asset {
        LoadedAsset::Tex {
            tex,
            rgba,
            texture_handle,
            zoom,
        } => {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(rgba.is_some(), egui::Button::new("Export PNG..."))
                    .clicked()
                {
                    action = Some(InspectorAction::ExportPng);
                }
                if ui.button("Replace from PNG...").clicked() {
                    action = Some(InspectorAction::ReplaceFromPng);
                }
                if is_staged && ui.button("Revert Override").clicked() {
                    action = Some(InspectorAction::RevertOverride);
                }
                ui.separator();
                ui.add(egui::Slider::new(zoom, 0.25..=8.0).text("Zoom").suffix("x"));
            });
            ui.add_space(6.0);

            if let Some(m) = &tex.meta {
                egui::Grid::new("tex_meta_grid")
                    .num_columns(4)
                    .striped(true)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("Version:");
                        ui.monospace(format!("v{}", tex.version));
                        ui.label("Flags:");
                        ui.monospace(format!("0x{:08X}", m.flags));
                        ui.end_row();

                        ui.label("Pixel Size:");
                        ui.monospace(format!("{} x {}", m.pix_width, m.pix_height));
                        ui.label("Mexel Size:");
                        ui.monospace(format!("{} x {}", m.mex_width, m.mex_height));
                        ui.end_row();

                        ui.label("Fine Mips:");
                        ui.monospace(format!("{}", m.fine_mip_levels));
                        ui.label("Frames:");
                        ui.monospace(format!("{}", m.frame_count));
                        ui.end_row();

                        ui.label("Alpha:");
                        ui.monospace(if m.has_alpha() { "yes" } else { "no" });
                        ui.label("Effect:");
                        ui.monospace(if tex.is_effect() { "yes" } else { "no" });
                        ui.end_row();
                    });
            }
            ui.separator();

            if let Some(handle) = texture_handle {
                let base_size = handle.size_vec2();
                let draw_size = (base_size * *zoom).max(Vec2::new(1.0, 1.0));
                egui::ScrollArea::both().show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(draw_size, egui::Sense::hover());
                    draw_checkerboard(ui.painter(), rect, 8.0);
                    ui.painter().image(
                        handle.id(),
                        rect,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                });
            } else {
                ui.label("Procedural/effect texture (no static mip0 frame pixels).");
            }
        }
        LoadedAsset::Mdl { mdl, viewport } => {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        mdl.frame_count > 0 && !mdl.mips.is_empty(),
                        egui::Button::new("Export OBJ..."),
                    )
                    .clicked()
                {
                    action = Some(InspectorAction::ExportObj);
                }
                if ui
                    .add_enabled(
                        mdl.frame_count > 0 && !mdl.mips.is_empty(),
                        egui::Button::new("Export Animated Bundle..."),
                    )
                    .clicked()
                {
                    action = Some(InspectorAction::ExportAnimSequence);
                }
                if ui.button("Replace from Static OBJ...").clicked() {
                    action = Some(InspectorAction::ReplaceFromObj);
                }
                if ui.button("Replace from Anim Manifest...").clicked() {
                    action = Some(InspectorAction::ReplaceFromAnimManifest);
                }
                if is_staged && ui.button("Revert Override").clicked() {
                    action = Some(InspectorAction::RevertOverride);
                }
                ui.separator();
                ui.checkbox(&mut viewport.shaded, "Shaded");
                ui.checkbox(&mut viewport.wireframe, "Wireframe");
                if mdl.mips.len() > 1 {
                    let max_mip = mdl.mips.len() - 1;
                    viewport.mip_index = viewport.mip_index.min(max_mip);
                    ui.add(egui::Slider::new(&mut viewport.mip_index, 0..=max_mip).text("MIP"));
                }
            });

            if mdl.frame_count > 1 {
                let max_frame = (mdl.frame_count as usize) - 1;
                if !mdl.anim.animations.is_empty() {
                    viewport.selected_anim =
                        viewport.selected_anim.min(mdl.anim.animations.len() - 1);
                    if viewport.playing {
                        let dt = ui.ctx().input(|i| i.stable_dt);
                        if let Some(wait_secs) = viewport.advance_animation(mdl, dt) {
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_secs_f32(
                                    wait_secs,
                                ));
                        }
                    }

                    ui.horizontal_wrapped(|ui| {
                        let cur_seq = &mdl.anim.animations[viewport.selected_anim];
                        let selected_label =
                            format!("{} ({}f)", cur_seq.name, cur_seq.frame_indices.len());
                        let mut next_anim = viewport.selected_anim;
                        egui::ComboBox::from_id_salt("mdl_anim_selector")
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                for (idx, seq) in mdl.anim.animations.iter().enumerate() {
                                    let label = format!(
                                        "{} ({}f, {:.3}s/f)",
                                        seq.name,
                                        seq.frame_indices.len(),
                                        seq.secs_per_frame
                                    );
                                    ui.selectable_value(&mut next_anim, idx, label);
                                }
                            });
                        if next_anim != viewport.selected_anim {
                            viewport.select_animation(next_anim, mdl);
                        }

                        let cur_seq = &mdl.anim.animations[viewport.selected_anim];
                        let seq_len = cur_seq.frame_indices.len();
                        let play_label = if viewport.playing { "Pause" } else { "Play" };
                        if ui
                            .add_enabled(seq_len > 1, egui::Button::new(play_label))
                            .clicked()
                        {
                            viewport.playing = !viewport.playing;
                            viewport.anim_time_accum = 0.0;
                            if viewport.playing {
                                ui.ctx().request_repaint();
                            }
                        }

                        if seq_len > 1 {
                            viewport.anim_cursor = viewport.anim_cursor.min(seq_len - 1);
                            if ui
                                .add(
                                    egui::Slider::new(&mut viewport.anim_cursor, 0..=(seq_len - 1))
                                        .text("Seq Frame"),
                                )
                                .changed()
                            {
                                viewport.anim_time_accum = 0.0;
                                viewport.sync_frame_from_anim(mdl);
                            }
                        } else {
                            viewport.sync_frame_from_anim(mdl);
                        }

                        ui.monospace(format!(
                            "Model Frame {} | {:.3}s/f",
                            viewport.frame_index, cur_seq.secs_per_frame
                        ));
                    });
                } else {
                    viewport.frame_index = viewport.frame_index.min(max_frame);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Slider::new(&mut viewport.frame_index, 0..=max_frame)
                                .text("Frame"),
                        );
                    });
                }
            }

            let cur_mip = mdl.mips.get(viewport.mip_index);
            egui::Grid::new("mdl_meta_grid")
                .num_columns(4)
                .striped(true)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Version:");
                    ui.monospace(mdl.version.as_str());
                    ui.label("Vertex Format:");
                    ui.monospace(mdl.vertex_format.as_str());
                    ui.end_row();

                    ui.label("Vertices:");
                    ui.monospace(format!("{}", mdl.vertex_count));
                    ui.label("Frames:");
                    ui.monospace(format!("{}", mdl.frame_count));
                    ui.end_row();

                    ui.label("MIPs:");
                    ui.monospace(format!("{}", mdl.mips.len()));
                    ui.label("Mexel Size:");
                    ui.monospace(format!("{} x {}", mdl.mex_width, mdl.mex_height));
                    ui.end_row();

                    ui.label("Polygons (MIP):");
                    ui.monospace(format!(
                        "{}",
                        cur_mip.map(|m| m.polygons.len()).unwrap_or(0)
                    ));
                    ui.label("Tex Verts (MIP):");
                    ui.monospace(format!(
                        "{}",
                        cur_mip.map(|m| m.tex_vertices.len()).unwrap_or(0)
                    ));
                    ui.end_row();

                    ui.label("Surfaces (MIP):");
                    ui.monospace(format!(
                        "{}",
                        cur_mip.map(|m| m.surfaces.len()).unwrap_or(0)
                    ));
                    ui.label("Attachments:");
                    ui.monospace(format!("{}", mdl.attachments.len()));
                    ui.end_row();
                });

            ui.separator();
            draw_mdl_viewport(ui, mdl, viewport);
        }
        LoadedAsset::Wld {
            wld,
            stats,
            class_counts,
            entity_search,
        } => {
            ui.label("Read-only world summary");
            ui.add_space(4.0);
            egui::Grid::new("wld_meta_grid")
                .num_columns(4)
                .striped(true)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    ui.label("World Name:");
                    ui.monospace(&wld.world_info.world_name);
                    ui.label("Missions (SSM3):");
                    ui.monospace(format!("{}", wld.world_info.missions.len()));
                    ui.end_row();

                    ui.label("Brushes:");
                    ui.monospace(format!("{}", stats.brushes));
                    ui.label("Sectors:");
                    ui.monospace(format!("{}", stats.sectors));
                    ui.end_row();

                    ui.label("Polygons:");
                    ui.monospace(format!("{}", stats.polygons));
                    ui.label("Portals:");
                    ui.monospace(format!("{}", stats.portals));
                    ui.end_row();

                    ui.label("MIPs:");
                    ui.monospace(format!("{}", stats.mips));
                    ui.label("Entities:");
                    ui.monospace(format!("{}", stats.entities));
                    ui.end_row();
                });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Filter entity classes:");
                ui.text_edit_singleline(entity_search);
            });
            let query = entity_search.trim().to_ascii_lowercase();

            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("wld_entities_grid")
                    .num_columns(2)
                    .striped(true)
                    .spacing([24.0, 4.0])
                    .show(ui, |ui| {
                        ui.strong("Count");
                        ui.strong("Entity Class (.ecl)");
                        ui.end_row();
                        for (cls, count) in class_counts.iter() {
                            if !query.is_empty() && !cls.to_ascii_lowercase().contains(&query) {
                                continue;
                            }
                            ui.monospace(format!("{count}"));
                            ui.monospace(cls);
                            ui.end_row();
                        }
                    });
            });
        }
        LoadedAsset::Other { size } => {
            ui.label(format!("Unsupported preview type ({size} bytes)."));
        }
        LoadedAsset::Error(msg) => {
            ui.colored_label(Color32::LIGHT_RED, msg);
        }
    }

    action
}
