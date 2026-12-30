use std::collections::BTreeMap;

use eframe::egui::{self, Color32};
use se1_import::wld::{
    angles_to_rotation_matrix, EntityInstance, EntityTrailer, PropertyValue, WldFile, WldStats,
    ENF_DELETED,
};

use crate::inspectors::InspectorAction;
use crate::vfs::AssetIndex;
use crate::wld_viewport::{
    draw_wld_viewport, WldRenderMesh, WldShadingMode, WldTextureCache, WldViewportState,
};

/// Editable UI state for a loaded `.wld` world asset.
pub struct WldInspectorState {
    pub wld: WldFile,
    pub stats: WldStats,
    pub class_counts: Vec<(String, usize)>,
    pub render_mesh: WldRenderMesh,
    pub textures: WldTextureCache,
    pub viewport: WldViewportState,
    pub entity_search: String,
    pub class_filter: Option<String>,
    pub selected_entity_id: Option<u32>,
    pub scroll_to_selected: bool,
    pub bg_color_hex: String,
    pub show_deleted: bool,
    pub brush_tex_search: String,
    pub brush_tex_edits: Vec<String>,
    pub dirty: bool,
}

impl WldInspectorState {
    pub fn new(ctx: &egui::Context, vfs: &AssetIndex, wld: WldFile) -> Self {
        let stats = wld.stats();
        let class_counts = compute_class_counts(&wld);
        let render_mesh = WldRenderMesh::from_wld(&wld);
        let textures = WldTextureCache::load(ctx, vfs, &render_mesh.texture_paths);
        let viewport = WldViewportState::from_mesh(&render_mesh);
        let bg_color_hex = format!("0x{:08X}", wld.background_color);
        let brush_tex_edits = wld.brush_dict_entries.clone();
        Self {
            wld,
            stats,
            class_counts,
            render_mesh,
            textures,
            viewport,
            entity_search: String::new(),
            class_filter: None,
            selected_entity_id: None,
            scroll_to_selected: false,
            bg_color_hex,
            show_deleted: false,
            brush_tex_search: String::new(),
            brush_tex_edits,
            dirty: false,
        }
    }

    /// Recomputes summary statistics and entity class counts after structural edits.
    pub fn refresh_stats(&mut self) {
        self.stats = self.wld.stats();
        self.class_counts = compute_class_counts(&self.wld);
    }

    /// Rebuilds the 3D render mesh and reloads brush textures from the VFS.
    pub fn refresh_preview(&mut self, ctx: &egui::Context, vfs: &AssetIndex) {
        self.render_mesh = WldRenderMesh::from_wld(&self.wld);
        self.textures = WldTextureCache::load(ctx, vfs, &self.render_mesh.texture_paths);
    }
}

/// Replaces a brush texture dictionary entry and updates every matching polygon texture layer.
/// Returns `false` if `index` is out of bounds or the path is unchanged.
pub fn swap_brush_texture(wld: &mut WldFile, index: usize, new_path: String) -> bool {
    let Some(entry) = wld.brush_dict_entries.get_mut(index) else {
        return false;
    };
    if *entry == new_path {
        return false;
    }
    let old_path = std::mem::replace(entry, new_path.clone());
    for brush in &mut wld.brushes {
        for mip in &mut brush.mips {
            for sector in &mut mip.sectors {
                for poly in &mut sector.polygons {
                    for layer in &mut poly.textures {
                        if layer.texture_file == old_path {
                            layer.texture_file = new_path.clone();
                        }
                    }
                }
            }
        }
    }
    true
}

fn compute_class_counts(wld: &WldFile) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for ent in &wld.entities {
        if (ent.flags & ENF_DELETED) != 0 {
            continue;
        }
        *counts.entry(ent.class_file.clone()).or_default() += 1;
    }
    let mut list: Vec<(String, usize)> = counts.into_iter().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list
}

fn short_class_name(class_file: &str) -> &str {
    class_file
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(class_file)
        .strip_suffix(".ecl")
        .unwrap_or_else(|| class_file.rsplit(['\\', '/']).next().unwrap_or(class_file))
}

fn parse_hex_u32(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .or_else(|| trimmed.strip_prefix('#'))
        .unwrap_or(trimmed);
    if hex.is_empty() || hex.len() > 8 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn clone_entity(wld: &mut WldFile, template_id: u32) -> Option<u32> {
    let template = wld.entities.iter().find(|e| e.entity_id == template_id)?;
    let mut cloned = template.clone();
    let new_id = wld.next_entity_id;
    wld.next_entity_id = wld.next_entity_id.saturating_add(1);
    cloned.entity_id = new_id;

    let is_deleted = (cloned.flags & ENF_DELETED) != 0;
    wld.entities.push(cloned);
    if !is_deleted {
        wld.entity_order.push(new_id);
    }
    for link in &mut wld.entity_sector_links {
        if link.entity_ids.contains(&template_id) && !link.entity_ids.contains(&new_id) {
            link.entity_ids.push(new_id);
        }
    }
    Some(new_id)
}

fn delete_entity(wld: &mut WldFile, target_id: u32) -> bool {
    let Some(ent) = wld.entities.iter_mut().find(|e| e.entity_id == target_id) else {
        return false;
    };
    ent.flags |= ENF_DELETED;
    wld.entity_order.retain(|&id| id != target_id);
    for link in &mut wld.entity_sector_links {
        link.entity_ids.retain(|&id| id != target_id);
    }
    true
}

/// Renders the interactive `.wld` inspector and entity editor.
pub fn draw_wld_inspector(
    ui: &mut egui::Ui,
    is_staged: bool,
    state: &mut WldInspectorState,
) -> Option<InspectorAction> {
    let mut action = None;

    // Toolbar
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(state.dirty, egui::Button::new("Stage Changes"))
            .clicked()
        {
            action = Some(InspectorAction::StageWld);
        }
        if ui.button("Export WLD JSON...").clicked() {
            action = Some(InspectorAction::ExportWldJson);
        }
        if ui.button("Export Map OBJ...").clicked() {
            action = Some(InspectorAction::ExportWldObj);
        }
        if ui.button("Apply WLD Patch...").clicked() {
            action = Some(InspectorAction::ApplyWldPatch);
        }
        if ui.button("Play Map in Engine").clicked() {
            action = Some(InspectorAction::PlayInEngine);
        }
        if is_staged && ui.button("Revert Override").clicked() {
            action = Some(InspectorAction::RevertOverride);
        }
        if state.dirty {
            ui.colored_label(Color32::from_rgb(240, 190, 70), "* Unstaged edits");
        }
    });
    ui.add_space(4.0);

    // Collapsible World Metadata section
    egui::CollapsingHeader::new("World Metadata")
        .id_salt("wld_metadata_header")
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("wld_editable_meta_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label("World Name:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut state.wld.world_info.world_name)
                                .desired_width(340.0),
                        )
                        .changed()
                    {
                        if let Some(bwi) = state.wld.brush_world_info.as_mut() {
                            bwi.world_name = state.wld.world_info.world_name.clone();
                        }
                        state.dirty = true;
                    }
                    ui.end_row();

                    ui.label("Description:");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut state.wld.world_info.description)
                                .desired_width(340.0),
                        )
                        .changed()
                    {
                        if let Some(bwi) = state.wld.brush_world_info.as_mut() {
                            bwi.description = state.wld.world_info.description.clone();
                        }
                        state.dirty = true;
                    }
                    ui.end_row();

                    ui.label("Background Color (0xRRGGBBAA):");
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut state.bg_color_hex)
                                .desired_width(120.0)
                                .font(egui::TextStyle::Monospace),
                        );
                        let parsed = parse_hex_u32(&state.bg_color_hex);
                        if resp.changed() {
                            if let Some(c) = parsed {
                                state.wld.background_color = c;
                                state.dirty = true;
                            }
                        }
                        let c = state.wld.background_color;
                        let swatch = Color32::from_rgb(
                            ((c >> 24) & 0xFF) as u8,
                            ((c >> 16) & 0xFF) as u8,
                            ((c >> 8) & 0xFF) as u8,
                        );
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 2.0, swatch);
                        if parsed.is_none() {
                            ui.colored_label(Color32::LIGHT_RED, "Invalid hex");
                        }
                    });
                    ui.end_row();
                });

            ui.add_space(4.0);
            egui::Grid::new("wld_counts_grid")
                .num_columns(4)
                .striped(true)
                .spacing([16.0, 3.0])
                .show(ui, |ui| {
                    ui.label("Brushes:");
                    ui.monospace(format!("{}", state.stats.brushes));
                    ui.label("Sectors:");
                    ui.monospace(format!("{}", state.stats.sectors));
                    ui.end_row();

                    ui.label("Polygons:");
                    ui.monospace(format!("{}", state.stats.polygons));
                    ui.label("Portals:");
                    ui.monospace(format!("{}", state.stats.portals));
                    ui.end_row();

                    ui.label("MIPs:");
                    ui.monospace(format!("{}", state.stats.mips));
                    ui.label("Entities:");
                    ui.monospace(format!("{}", state.stats.entities));
                    ui.end_row();

                    ui.label("Vertices:");
                    ui.monospace(format!("{}", state.stats.vertices));
                    ui.label("BSP Nodes:");
                    ui.monospace(format!("{}", state.stats.bsp_nodes));
                    ui.end_row();

                    ui.label("Missions (SSM3):");
                    ui.monospace(format!("{}", state.wld.world_info.missions.len()));
                    ui.label("Brush Textures:");
                    ui.monospace(format!("{}", state.wld.brush_dict_entries.len()));
                    ui.end_row();
                });
        });

    egui::CollapsingHeader::new("3D Map Preview")
        .id_salt("wld_3d_preview_header")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(
                    &mut state.viewport.shading_mode,
                    WldShadingMode::Textured,
                    "Textured",
                );
                ui.selectable_value(
                    &mut state.viewport.shading_mode,
                    WldShadingMode::FlatLit,
                    "Flat-Lit",
                );
                ui.selectable_value(
                    &mut state.viewport.shading_mode,
                    WldShadingMode::Wireframe,
                    "Wireframe",
                );
                ui.separator();
                ui.checkbox(&mut state.viewport.show_entities, "Entity Markers");
                if ui.button("Reset Camera").clicked() {
                    state.viewport.reset_camera(&state.render_mesh);
                }
                if ui
                    .add_enabled(
                        state.selected_entity_id.is_some(),
                        egui::Button::new("Focus Selected"),
                    )
                    .clicked()
                {
                    if let Some(sel_id) = state.selected_entity_id {
                        if let Some(ent) = state.wld.entities.iter().find(|e| e.entity_id == sel_id)
                        {
                            state.viewport.focus_point(ent.placement.position, 28.0);
                        }
                    }
                }
            });
            if let Some(picked_id) = draw_wld_viewport(
                ui,
                &state.wld,
                &state.render_mesh,
                &state.textures,
                &mut state.viewport,
                state.selected_entity_id,
                state.show_deleted,
            ) {
                state.selected_entity_id = Some(picked_id);
                state.scroll_to_selected = true;
                if let Some(ent) = state.wld.entities.iter().find(|e| e.entity_id == picked_id) {
                    if let Some(cf) = &state.class_filter {
                        if &ent.class_file != cf {
                            state.class_filter = None;
                        }
                    }
                    let q = state.entity_search.trim().to_ascii_lowercase();
                    if !q.is_empty() {
                        let disp = ent.display_name().unwrap_or("");
                        let matches = picked_id.to_string().contains(&q)
                            || ent.class_file.to_ascii_lowercase().contains(&q)
                            || disp.to_ascii_lowercase().contains(&q);
                        if !matches {
                            state.entity_search.clear();
                        }
                    }
                }
            }
        });

    let brush_tex_count = state.wld.brush_dict_entries.len();
    egui::CollapsingHeader::new(format!("Brush Textures ({brush_tex_count})"))
        .id_salt("wld_brush_textures_header")
        .default_open(false)
        .show(ui, |ui| {
            if state.brush_tex_edits.len() != brush_tex_count {
                state.brush_tex_edits = state.wld.brush_dict_entries.clone();
            }
            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.brush_tex_search)
                        .hint_text("Filter texture path...")
                        .desired_width(240.0),
                );
            });
            let query = state.brush_tex_search.trim().to_ascii_lowercase();
            let mut apply_idx: Option<usize> = None;
            egui::ScrollArea::vertical()
                .id_salt("wld_brush_textures_scroll")
                .max_height(220.0)
                .show(ui, |ui| {
                    egui::Grid::new("wld_brush_textures_grid")
                        .num_columns(3)
                        .striped(true)
                        .spacing([8.0, 4.0])
                        .show(ui, |ui| {
                            for idx in 0..brush_tex_count {
                                let current = &state.wld.brush_dict_entries[idx];
                                let edit = &mut state.brush_tex_edits[idx];
                                if !query.is_empty()
                                    && !current.to_ascii_lowercase().contains(&query)
                                    && !edit.to_ascii_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                ui.monospace(format!("{idx}:"));
                                let resp = ui.add(
                                    egui::TextEdit::singleline(edit)
                                        .desired_width(320.0)
                                        .font(egui::TextStyle::Monospace),
                                );
                                let enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let changed = edit != current;
                                if ui
                                    .add_enabled(changed, egui::Button::new("Apply"))
                                    .clicked()
                                    || (changed && enter)
                                {
                                    apply_idx = Some(idx);
                                }
                                ui.end_row();
                            }
                        });
                });
            if let Some(idx) = apply_idx {
                let new_path = state.brush_tex_edits[idx].clone();
                if swap_brush_texture(&mut state.wld, idx, new_path) {
                    state.dirty = true;
                    action = Some(InspectorAction::RefreshWldPreview);
                }
            }
        });

    ui.separator();

    // Filter controls
    ui.horizontal_wrapped(|ui| {
        ui.label("Search:");
        ui.add(
            egui::TextEdit::singleline(&mut state.entity_search)
                .hint_text("ID, class, or name")
                .desired_width(180.0),
        );

        let selected_cls_label = state
            .class_filter
            .as_deref()
            .map(short_class_name)
            .unwrap_or("All classes");
        egui::ComboBox::from_id_salt("wld_class_filter")
            .selected_text(selected_cls_label)
            .width(180.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(state.class_filter.is_none(), "All classes")
                    .clicked()
                {
                    state.class_filter = None;
                }
                for (cls, count) in &state.class_counts {
                    let label = format!("{} ({count})", short_class_name(cls));
                    let is_sel = state.class_filter.as_deref() == Some(cls.as_str());
                    if ui.selectable_label(is_sel, label).clicked() {
                        state.class_filter = Some(cls.clone());
                    }
                }
            });

        ui.checkbox(&mut state.show_deleted, "Show deleted");
    });

    ui.add_space(4.0);

    // Split entity list + selected entity editor
    let avail = ui.available_size();
    let list_width = (avail.x * 0.42).clamp(240.0, 420.0);
    let body_height = (avail.y - 8.0).max(160.0);

    ui.horizontal_top(|ui| {
        // Left column: entity list
        ui.allocate_ui_with_layout(
            egui::vec2(list_width, body_height),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                let query = state.entity_search.trim().to_ascii_lowercase();
                let mut visible_count = 0usize;

                egui::ScrollArea::vertical()
                    .id_salt("wld_entity_list_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for ent in &state.wld.entities {
                            let is_deleted = (ent.flags & ENF_DELETED) != 0;
                            if is_deleted && !state.show_deleted {
                                continue;
                            }
                            if let Some(cf) = &state.class_filter {
                                if &ent.class_file != cf {
                                    continue;
                                }
                            }
                            let disp_name = ent.display_name().unwrap_or("");
                            if !query.is_empty() {
                                let id_str = ent.entity_id.to_string();
                                let matches_id = id_str.contains(&query);
                                let matches_cls =
                                    ent.class_file.to_ascii_lowercase().contains(&query);
                                let matches_name = disp_name.to_ascii_lowercase().contains(&query);
                                if !matches_id && !matches_cls && !matches_name {
                                    continue;
                                }
                            }
                            visible_count += 1;

                            let pos = ent.placement.position;
                            let short_cls = short_class_name(&ent.class_file);
                            let mut label = format!("#{} {}", ent.entity_id, short_cls);
                            if !disp_name.is_empty() {
                                label.push_str(&format!(" — {disp_name}"));
                            }
                            if is_deleted {
                                label.push_str(" [DEL]");
                            }
                            label.push_str(&format!(
                                " ({:.1}, {:.1}, {:.1})",
                                pos[0], pos[1], pos[2]
                            ));

                            let is_sel = state.selected_entity_id == Some(ent.entity_id);
                            let text = if is_deleted {
                                egui::RichText::new(label)
                                    .color(Color32::GRAY)
                                    .strikethrough()
                            } else {
                                egui::RichText::new(label).size(12.0)
                            };
                            let resp = ui.selectable_label(is_sel, text);
                            if is_sel && state.scroll_to_selected {
                                resp.scroll_to_me(Some(egui::Align::Center));
                                state.scroll_to_selected = false;
                            }
                            if resp.clicked() {
                                state.selected_entity_id = Some(ent.entity_id);
                            }
                        }
                        if visible_count == 0 {
                            ui.weak("No matching entities.");
                        }
                    });
            },
        );

        ui.separator();

        // Right column: selected entity editor
        let detail_width = ui.available_width().max(240.0);
        ui.allocate_ui_with_layout(
            egui::vec2(detail_width, body_height),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                let Some(sel_id) = state.selected_entity_id else {
                    ui.weak("Select an entity from the list to inspect or edit.");
                    return;
                };

                let mut pending_clone = false;
                let mut pending_delete = false;
                let mut modified = false;

                if let Some(ent) = state
                    .wld
                    .entities
                    .iter_mut()
                    .find(|e| e.entity_id == sel_id)
                {
                    draw_entity_editor(
                        ui,
                        ent,
                        &mut pending_clone,
                        &mut pending_delete,
                        &mut modified,
                    );
                } else {
                    state.selected_entity_id = None;
                    ui.weak("Selected entity no longer exists.");
                    return;
                }

                if modified {
                    state.dirty = true;
                }
                if pending_clone {
                    if let Some(new_id) = clone_entity(&mut state.wld, sel_id) {
                        state.selected_entity_id = Some(new_id);
                        state.refresh_stats();
                        state.dirty = true;
                    }
                } else if pending_delete && delete_entity(&mut state.wld, sel_id) {
                    state.selected_entity_id = None;
                    state.refresh_stats();
                    state.dirty = true;
                }
            },
        );
    });

    action
}

fn draw_entity_editor(
    ui: &mut egui::Ui,
    ent: &mut EntityInstance,
    pending_clone: &mut bool,
    pending_delete: &mut bool,
    modified: &mut bool,
) {
    ui.horizontal_wrapped(|ui| {
        ui.strong(format!("Entity #{}", ent.entity_id));
        if (ent.flags & ENF_DELETED) != 0 {
            ui.colored_label(Color32::LIGHT_RED, "[DELETED]");
        }
        if ui.button("Clone Entity").clicked() {
            *pending_clone = true;
        }
        if (ent.flags & ENF_DELETED) == 0 && ui.button("Delete Entity").clicked() {
            *pending_delete = true;
        }
    });
    ui.monospace(&ent.class_file);
    ui.separator();

    // Transform & Flags
    egui::Grid::new("wld_ent_transform_grid")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            ui.label("Position (X, Y, Z):");
            ui.horizontal(|ui| {
                let mut changed = false;
                changed |= ui
                    .add(egui::DragValue::new(&mut ent.placement.position[0]).speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut ent.placement.position[1]).speed(0.1))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut ent.placement.position[2]).speed(0.1))
                    .changed();
                if changed {
                    *modified = true;
                }
            });
            ui.end_row();

            ui.label("Rotation (H, P, B):");
            ui.horizontal(|ui| {
                let mut changed = false;
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut ent.placement.angles[0])
                            .speed(0.5)
                            .suffix("°"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut ent.placement.angles[1])
                            .speed(0.5)
                            .suffix("°"),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut ent.placement.angles[2])
                            .speed(0.5)
                            .suffix("°"),
                    )
                    .changed();
                if changed {
                    ent.rotation = angles_to_rotation_matrix(ent.placement.angles);
                    *modified = true;
                }
            });
            ui.end_row();

            ui.label("Flags / Spawn:");
            ui.horizontal(|ui| {
                ui.monospace(format!("flags=0x{:08X}", ent.flags));
                ui.monospace(format!("spawn=0x{:08X}", ent.spawn_flags));
                ui.monospace(format!("phys=0x{:08X}", ent.physics_flags));
                ui.monospace(format!("coll=0x{:08X}", ent.collision_flags));
            });
            ui.end_row();
        });

    // Subclass Trailer (ENT4) editor
    match &mut ent.trailer {
        EntityTrailer::Empty => {}
        EntityTrailer::Live {
            health,
            rational,
            extra_bytes,
        } => {
            ui.separator();
            ui.strong("Subclass Trailer (ENT4)");
            egui::Grid::new("wld_ent_trailer_grid")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.label("Health:");
                    if ui.add(egui::DragValue::new(health).speed(1.0)).changed() {
                        *modified = true;
                    }
                    ui.end_row();

                    if let Some(rat) = rational.as_mut() {
                        ui.label("Timer:");
                        if ui
                            .add(egui::DragValue::new(&mut rat.timer).speed(0.05))
                            .changed()
                        {
                            *modified = true;
                        }
                        ui.end_row();

                        ui.label("State Stack:");
                        ui.horizontal_wrapped(|ui| {
                            if rat.state_stack.is_empty() {
                                ui.weak("(empty)");
                            } else {
                                for (i, st) in rat.state_stack.iter_mut().enumerate() {
                                    ui.push_id(i, |ui| {
                                        if ui.add(egui::DragValue::new(st)).changed() {
                                            *modified = true;
                                        }
                                    });
                                }
                            }
                        });
                        ui.end_row();
                    }

                    if !extra_bytes.is_empty() {
                        ui.label("Extra Tail:");
                        ui.monospace(format!("{} bytes (preserved verbatim)", extra_bytes.len()));
                        ui.end_row();
                    }
                });
        }
        EntityTrailer::Raw(raw) => {
            ui.separator();
            ui.weak(format!(
                "Subclass Trailer (ENT4): {} raw bytes (preserved verbatim)",
                raw.len()
            ));
        }
    }

    ui.separator();
    ui.strong(format!("Properties ({})", ent.properties.len()));

    egui::ScrollArea::vertical()
        .id_salt("wld_ent_props_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if ent.properties.is_empty() {
                ui.weak("No PRPS properties.");
                return;
            }
            egui::Grid::new("wld_ent_props_grid")
                .num_columns(2)
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    for (idx, prop) in ent.properties.iter_mut().enumerate() {
                        ui.monospace(format!("0x{:08X} (t{})", prop.id, prop.prop_type));
                        ui.push_id(idx, |ui| {
                            if draw_property_value(ui, &mut prop.value) {
                                *modified = true;
                            }
                        });
                        ui.end_row();
                    }
                });
        });
}

fn draw_property_value(ui: &mut egui::Ui, val: &mut PropertyValue) -> bool {
    match val {
        PropertyValue::String(s)
        | PropertyValue::StringTrans(s)
        | PropertyValue::FileName(s)
        | PropertyValue::FileNameNoDep(s) => ui
            .add(egui::TextEdit::singleline(s).desired_width(220.0))
            .changed(),
        PropertyValue::Float(v) | PropertyValue::Range(v) => {
            ui.add(egui::DragValue::new(v).speed(0.1)).changed()
        }
        PropertyValue::Angle(v) => ui
            .add(egui::DragValue::new(v).speed(0.5).suffix("°"))
            .changed(),
        PropertyValue::Bool(b) => ui.checkbox(b, "").changed(),
        PropertyValue::Enum(v)
        | PropertyValue::Index(v)
        | PropertyValue::Animation(v)
        | PropertyValue::IlluminationType(v)
        | PropertyValue::EntityPtr(v) => ui.add(egui::DragValue::new(v)).changed(),
        PropertyValue::Color(c) => {
            let mut rgb = [
                ((*c >> 24) & 0xFF) as u8,
                ((*c >> 16) & 0xFF) as u8,
                ((*c >> 8) & 0xFF) as u8,
            ];
            let alpha = *c & 0xFF;
            let mut changed = ui.color_edit_button_srgb(&mut rgb).changed();
            if changed {
                *c = ((rgb[0] as u32) << 24)
                    | ((rgb[1] as u32) << 16)
                    | ((rgb[2] as u32) << 8)
                    | alpha;
            }
            let mut hex = format!("0x{:08X}", *c);
            if ui
                .add(
                    egui::TextEdit::singleline(&mut hex)
                        .desired_width(96.0)
                        .font(egui::TextStyle::Monospace),
                )
                .changed()
            {
                if let Some(parsed) = parse_hex_u32(&hex) {
                    *c = parsed;
                    changed = true;
                }
            }
            changed
        }
        PropertyValue::Flags(f) => {
            let mut hex = format!("0x{:08X}", *f);
            if ui
                .add(
                    egui::TextEdit::singleline(&mut hex)
                        .desired_width(110.0)
                        .font(egui::TextStyle::Monospace),
                )
                .changed()
            {
                if let Some(parsed) = parse_hex_u32(&hex) {
                    *f = parsed;
                    return true;
                }
            }
            false
        }
        PropertyValue::Float3D(v) => {
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui.add(egui::DragValue::new(&mut v[0]).speed(0.1)).changed();
                changed |= ui.add(egui::DragValue::new(&mut v[1]).speed(0.1)).changed();
                changed |= ui.add(egui::DragValue::new(&mut v[2]).speed(0.1)).changed();
            });
            changed
        }
        PropertyValue::Angle3D(v) => {
            let mut changed = false;
            ui.horizontal(|ui| {
                changed |= ui
                    .add(egui::DragValue::new(&mut v[0]).speed(0.5).suffix("°"))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut v[1]).speed(0.5).suffix("°"))
                    .changed();
                changed |= ui
                    .add(egui::DragValue::new(&mut v[2]).speed(0.5).suffix("°"))
                    .changed();
            });
            changed
        }
        PropertyValue::ModelObject(m) => {
            ui.monospace(format!("Model: {}", m.model_file));
            false
        }
        PropertyValue::AnimObject { texture_file, .. } => {
            ui.monospace(format!("AnimTex: {texture_file}"));
            false
        }
        PropertyValue::SoundObject(s) => {
            let mut changed = false;
            ui.vertical(|ui| {
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut s.sound_file).desired_width(240.0))
                    .changed();
                let p = &mut s.params;
                ui.horizontal_wrapped(|ui| {
                    ui.label("falloff");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.falloff).speed(0.1))
                        .changed();
                    ui.label("hotspot");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.hotspot).speed(0.1))
                        .changed();
                    ui.label("max_vol");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut p.max_vol)
                                .speed(0.01)
                                .range(0.0..=1.0),
                        )
                        .changed();
                    ui.label("pitch");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.pitch).speed(0.01))
                        .changed();
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("flags");
                    let mut hex = format!("0x{:08X}", p.flags as u32);
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut hex)
                                .desired_width(92.0)
                                .font(egui::TextStyle::Monospace),
                        )
                        .changed()
                    {
                        if let Some(parsed) = parse_hex_u32(&hex) {
                            p.flags = parsed as i32;
                            changed = true;
                        }
                    }
                    ui.label("L");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.left_vol).speed(0.01))
                        .changed();
                    ui.label("R");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.right_vol).speed(0.01))
                        .changed();
                    ui.label("pshift");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.pitch_shift).speed(0.01))
                        .changed();
                    ui.label("delay");
                    changed |= ui
                        .add(egui::DragValue::new(&mut p.delay).speed(0.05))
                        .changed();
                });
            });
            changed
        }
        PropertyValue::FloatAABBox3D(b) => {
            ui.monospace(format!(
                "BBox min({:.2},{:.2},{:.2}) max({:.2},{:.2},{:.2})",
                b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]
            ));
            false
        }
        PropertyValue::FloatPlane3D(p) => {
            ui.monospace(format!(
                "Plane n({:.2},{:.2},{:.2}) d={:.2}",
                p.normal[0], p.normal[1], p.normal[2], p.distance
            ));
            false
        }
        PropertyValue::Placement3D(p) => {
            ui.monospace(format!(
                "Pos({:.2},{:.2},{:.2}) Ang({:.1},{:.1},{:.1})",
                p.position[0], p.position[1], p.position[2], p.angles[0], p.angles[1], p.angles[2]
            ));
            false
        }
        PropertyValue::FloatQuat3D(q) => {
            ui.monospace(format!(
                "Quat({:.3},{:.3},{:.3},{:.3})",
                q[0], q[1], q[2], q[3]
            ));
            false
        }
        PropertyValue::FloatMatrix3D(_) => {
            ui.monospace("Matrix3x3 (read-only)");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use se1_import::wld::{
        BackdropParams, Brush, BrushMip, BrushPolygon, BrushPolygonProperties, BrushSector,
        BrushTextureLayer, ShadowMapMeta, WorldInfo,
    };
    use se1_import::Placement3D;

    #[test]
    fn test_swap_brush_texture_updates_dict_and_polygons() {
        let poly_tex_0 = BrushTextureLayer {
            texture_file: "Textures/Old.tex".to_string(),
            ..Default::default()
        };
        let poly_tex_1 = BrushTextureLayer {
            texture_file: "Textures/Keep.tex".to_string(),
            ..Default::default()
        };
        let poly_tex_2 = BrushTextureLayer::default();

        let poly = BrushPolygon {
            plane_index: 0,
            color: 0,
            flags: 0,
            textures: [poly_tex_0, poly_tex_1, poly_tex_2],
            properties: BrushPolygonProperties::default(),
            poly_edges: Vec::new(),
            tri_verts: Vec::new(),
            tri_elems: Vec::new(),
            shadow_map: ShadowMapMeta {
                tag: *b"SHM\0",
                flags: 0,
                first_mip_level: 0,
                mex_offset_x: 0,
                mex_offset_y: 0,
                mex_width: 0,
                mex_height: 0,
                layer_chunk: None,
                shal_version: 0,
                poly_size_u: 0,
                poly_size_v: 0,
                layers: Vec::new(),
            },
            shadow_color: 0,
        };

        let mut wld = WldFile {
            build_major: None,
            brush_world_info: None,
            has_brush_dict: true,
            brush_dict_entries: vec![
                "Textures/Old.tex".to_string(),
                "Textures/Keep.tex".to_string(),
            ],
            brushes: vec![Brush {
                version: 0,
                mips: vec![BrushMip {
                    has_brmp: false,
                    legacy_mip_factor: None,
                    max_distance: 100.0,
                    sectors: vec![BrushSector {
                        has_bsc_tag: false,
                        version: 0,
                        name: String::new(),
                        color: 0,
                        ambient: 0,
                        flags: 0,
                        flags2: 0,
                        vis_flags: 0,
                        vertices: Vec::new(),
                        planes: Vec::new(),
                        edges: Vec::new(),
                        bpo_version: 0,
                        polygons: vec![poly],
                        has_bsp0: false,
                        bsp_nodes: Vec::new(),
                    }],
                }],
            }],
            has_psls: false,
            portal_sector_links: Vec::new(),
            has_trar: false,
            terrain_count: 0,
            has_state_dict: false,
            state_dict_entries: Vec::new(),
            state_version: 0,
            world_info: WorldInfo {
                has_dtrs: false,
                world_name: String::new(),
                spawn_flags: 0,
                description: String::new(),
                has_ssm3: false,
                missions: Vec::new(),
            },
            background_color: 0,
            has_nfid: false,
            next_entity_id: 1,
            bg_viewer_id: -1,
            backdrop: BackdropParams {
                up_file: String::new(),
                front_file: String::new(),
                right_file: String::new(),
                params: [0.0; 12],
            },
            backdrop_object: String::new(),
            view_focus: Placement3D {
                position: [0.0; 3],
                angles: [0.0; 3],
            },
            view_target_dist: 10.0,
            thumb_focus: None,
            entity_by_id: false,
            entities: Vec::new(),
            has_enor: false,
            entity_order: Vec::new(),
            has_esl2: false,
            entity_sector_links: Vec::new(),
        };

        assert!(!swap_brush_texture(
            &mut wld,
            99,
            "Textures/X.tex".to_string()
        ));
        assert!(!swap_brush_texture(
            &mut wld,
            0,
            "Textures/Old.tex".to_string()
        ));
        assert!(swap_brush_texture(
            &mut wld,
            0,
            "Textures/New.tex".to_string()
        ));

        assert_eq!(wld.brush_dict_entries[0], "Textures/New.tex");
        assert_eq!(wld.brush_dict_entries[1], "Textures/Keep.tex");
        let layers = &wld.brushes[0].mips[0].sectors[0].polygons[0].textures;
        assert_eq!(layers[0].texture_file, "Textures/New.tex");
        assert_eq!(layers[1].texture_file, "Textures/Keep.tex");
    }
}
