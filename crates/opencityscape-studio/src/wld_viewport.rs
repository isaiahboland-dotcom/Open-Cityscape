//! Interactive 3D `.wld` brush geometry and entity marker viewport rendered via `egui::Painter`.

use std::collections::HashMap;

use eframe::egui::{
    self, Color32, ColorImage, Key, Pos2, Rect, Sense, Stroke, TextureFilter, TextureHandle,
    TextureId, TextureOptions, TextureWrapMode, Vec2,
};
use se1_import::tex::TexFile;
use se1_import::wld::{
    brush_owners, compute_polygon_uv, rotate_normal, transform_point, triangulate_polygon, WldFile,
    BPOF_INVISIBLE, BPOF_PORTAL, BSCF_INVISIBLE, ENF_DELETED,
};

use crate::vfs::AssetIndex;

/// Shading mode for the `.wld` 3D map viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WldShadingMode {
    Textured,
    FlatLit,
    Wireframe,
}

/// Decoded and GPU-uploaded `.tex` entry cached for `.wld` brush rendering.
pub struct CachedWldTexture {
    pub handle: TextureHandle,
    /// Scale applied to normalized SE1 brush UVs to convert into texture `[0, 1]` repeat space.
    pub uv_scale: [f32; 2],
}

/// Per-world cache of decoded brush `.tex` handles indexed by `WldRenderMesh::texture_paths` slot.
#[derive(Default)]
pub struct WldTextureCache {
    slots: Vec<Option<CachedWldTexture>>,
    pub resolved_count: usize,
    pub total_count: usize,
}

impl WldTextureCache {
    /// Resolves, decodes, and uploads all requested brush `.tex` assets from the active VFS.
    /// Missing, unparseable, or procedural textures gracefully remain `None` (flat-lit fallback).
    pub fn load(ctx: &egui::Context, vfs: &AssetIndex, texture_paths: &[String]) -> Self {
        let total_count = texture_paths.len();
        if total_count == 0 {
            return Self::default();
        }
        let batch = vfs.read_assets_batch(texture_paths);
        let tex_opts = TextureOptions {
            magnification: TextureFilter::Linear,
            minification: TextureFilter::Linear,
            wrap_mode: TextureWrapMode::Repeat,
            ..Default::default()
        };

        let mut slots = Vec::with_capacity(total_count);
        let mut resolved_count = 0usize;
        for path in texture_paths {
            let cached = batch.get(path).and_then(|bytes| {
                let tex = TexFile::parse(bytes).ok()?;
                let (w, h, pixels) = tex.decode_mip0_rgba(0).ok()??;
                if w == 0 || h == 0 {
                    return None;
                }
                let uv_scale = match tex.meta.as_ref() {
                    Some(m) if m.mex_width > 0 && m.mex_height > 0 => [
                        1024.0 / (m.mex_width as f32),
                        1024.0 / (m.mex_height as f32),
                    ],
                    _ => [1.0, 1.0],
                };
                let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &pixels);
                let handle = ctx.load_texture(format!("wld_tex:{path}"), image, tex_opts);
                Some(CachedWldTexture { handle, uv_scale })
            });
            if cached.is_some() {
                resolved_count += 1;
            }
            slots.push(cached);
        }

        Self {
            slots,
            resolved_count,
            total_count,
        }
    }

    pub fn get(&self, slot: Option<u16>) -> Option<&CachedWldTexture> {
        self.slots.get(slot? as usize).and_then(|opt| opt.as_ref())
    }
}

/// Single triangle of solid `.wld` brush geometry pre-transformed into world space.
#[derive(Debug, Clone, Copy)]
pub struct WldRenderTri {
    pub indices: [u32; 3],
    pub normal: [f32; 3],
    pub base_color: [u8; 3],
    pub uvs: [[f32; 2]; 3],
    pub tex_slot: Option<u16>,
}

/// Pre-extracted mip-0 brush mesh cached for responsive interactive viewport rendering.
#[derive(Debug, Clone)]
pub struct WldRenderMesh {
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<WldRenderTri>,
    pub texture_paths: Vec<String>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub bounds_min: [f32; 3],
    #[cfg_attr(not(test), allow(dead_code))]
    pub bounds_max: [f32; 3],
    pub center: [f32; 3],
    pub radius: f32,
}

impl WldRenderMesh {
    /// Builds a world-space render mesh from mip 0 of every brush, filtering invisible/portal faces.
    pub fn from_wld(wld: &WldFile) -> Self {
        let owners = brush_owners(wld);
        let mut vertices: Vec<[f32; 3]> = Vec::new();
        let mut triangles: Vec<WldRenderTri> = Vec::new();
        let mut texture_paths: Vec<String> = Vec::new();
        let mut tex_index: HashMap<String, u16> = HashMap::new();

        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];

        for (bi, brush) in wld.brushes.iter().enumerate() {
            let Some(mip) = brush.mips.first() else {
                continue;
            };
            let (pos, rot) = if let Some(ent) = owners.get(&bi) {
                (ent.placement.position, ent.rotation)
            } else {
                (
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                )
            };

            for (si, sec) in mip.sectors.iter().enumerate() {
                if (sec.flags & BSCF_INVISIBLE) != 0 {
                    continue;
                }
                let base_v = vertices.len() as u32;
                let mut any_poly = false;
                let sector_tint = sector_color(bi, si);

                for poly in &sec.polygons {
                    if (poly.flags & (BPOF_INVISIBLE | BPOF_PORTAL)) != 0 {
                        continue;
                    }
                    let tris = triangulate_polygon(sec, poly);
                    if tris.is_empty() {
                        continue;
                    }
                    let plane_opt = if poly.plane_index >= 0 {
                        sec.planes.get(poly.plane_index as usize)
                    } else {
                        None
                    };
                    let plane_normal = plane_opt.map(|pl| rotate_normal(&pl.normal, rot));
                    let surf_tint = surface_tint(sector_tint, poly.properties.surface_type);

                    let tex_layer = &poly.textures[0];
                    let tex_slot = if !tex_layer.texture_file.is_empty() {
                        if let Some(&slot) = tex_index.get(&tex_layer.texture_file) {
                            Some(slot)
                        } else if texture_paths.len() < u16::MAX as usize {
                            let slot = texture_paths.len() as u16;
                            texture_paths.push(tex_layer.texture_file.clone());
                            tex_index.insert(tex_layer.texture_file.clone(), slot);
                            Some(slot)
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    for [a, b, c] in tris {
                        if a >= sec.vertices.len()
                            || b >= sec.vertices.len()
                            || c >= sec.vertices.len()
                            || a == b
                            || b == c
                            || a == c
                        {
                            continue;
                        }
                        any_poly = true;
                        let normal = plane_normal.unwrap_or_else(|| {
                            let va = sec.vertices[a];
                            let vb = sec.vertices[b];
                            let vc = sec.vertices[c];
                            let e1 = [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]];
                            let e2 = [vc[0] - va[0], vc[1] - va[1], vc[2] - va[2]];
                            let n = [
                                e1[1] * e2[2] - e1[2] * e2[1],
                                e1[2] * e2[0] - e1[0] * e2[2],
                                e1[0] * e2[1] - e1[1] * e2[0],
                            ];
                            rotate_normal(&n, rot)
                        });
                        let uvs = if let Some(pl) = plane_opt {
                            [
                                compute_polygon_uv(&sec.vertices[a], pl, tex_layer),
                                compute_polygon_uv(&sec.vertices[b], pl, tex_layer),
                                compute_polygon_uv(&sec.vertices[c], pl, tex_layer),
                            ]
                        } else {
                            [[0.0, 0.0]; 3]
                        };
                        triangles.push(WldRenderTri {
                            indices: [base_v + a as u32, base_v + b as u32, base_v + c as u32],
                            normal,
                            base_color: surf_tint,
                            uvs,
                            tex_slot,
                        });
                    }
                }

                if any_poly {
                    for v in &sec.vertices {
                        let w = transform_point(v, rot, pos);
                        let wf = [w[0] as f32, w[1] as f32, w[2] as f32];
                        if wf[0].is_finite() && wf[1].is_finite() && wf[2].is_finite() {
                            for axis in 0..3 {
                                min[axis] = min[axis].min(wf[axis]);
                                max[axis] = max[axis].max(wf[axis]);
                            }
                        }
                        vertices.push(wf);
                    }
                }
            }
        }

        if !min[0].is_finite() {
            min = [-10.0, -10.0, -10.0];
            max = [10.0, 10.0, 10.0];
        }
        let center = [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ];
        let ext = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
        let radius = (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]).sqrt() * 0.5;
        let radius = if radius.is_finite() && radius > 1.0 {
            radius
        } else {
            10.0
        };

        Self {
            vertices,
            triangles,
            texture_paths,
            bounds_min: min,
            bounds_max: max,
            center,
            radius,
        }
    }
}

fn sector_color(brush_idx: usize, sector_idx: usize) -> [u8; 3] {
    let h = brush_idx
        .wrapping_mul(2_654_435_761)
        .wrapping_add(sector_idx.wrapping_mul(1_013_904_223));
    let r = 135 + (h & 0x3F) as u8;
    let g = 140 + ((h >> 8) & 0x3F) as u8;
    let b = 150 + ((h >> 16) & 0x3F) as u8;
    [r, g, b]
}

fn surface_tint(base: [u8; 3], surface_type: u8) -> [u8; 3] {
    if surface_type == 0 {
        return base;
    }
    let s = (surface_type as i16 % 5) - 2;
    let adj = |v: u8, d: i16| -> u8 { (v as i16 + d * 8).clamp(80, 235) as u8 };
    [adj(base[0], s), adj(base[1], -s), adj(base[2], s / 2)]
}

#[derive(Debug, Clone)]
struct DrawTri {
    avg_z: f32,
    pts: [Pos2; 3],
    uvs: [[f32; 2]; 3],
    color: Color32,
    tex_id: TextureId,
}

#[derive(Debug, Clone)]
struct ProjectedEntity {
    pos: Pos2,
    cam_z: f32,
    entity_id: u32,
    class_file: usize,
}

/// Interactive orbit/fly camera, display toggles, and reusable scratch buffers for the `.wld` 3D viewport.
#[derive(Debug, Clone)]
pub struct WldViewportState {
    pub target: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub shading_mode: WldShadingMode,
    pub show_entities: bool,
    cam_verts: Vec<[f32; 3]>,
    proj_verts: Vec<Option<Pos2>>,
    draw_tris: Vec<DrawTri>,
    projected_entities: Vec<ProjectedEntity>,
}

impl WldViewportState {
    pub fn from_mesh(mesh: &WldRenderMesh) -> Self {
        Self {
            target: mesh.center,
            yaw: 0.75,
            pitch: 0.45,
            distance: (mesh.radius * 1.9).clamp(8.0, 2500.0),
            shading_mode: WldShadingMode::Textured,
            show_entities: true,
            cam_verts: Vec::with_capacity(mesh.vertices.len()),
            proj_verts: Vec::with_capacity(mesh.vertices.len()),
            draw_tris: Vec::with_capacity(mesh.triangles.len()),
            projected_entities: Vec::new(),
        }
    }

    pub fn reset_camera(&mut self, mesh: &WldRenderMesh) {
        self.target = mesh.center;
        self.yaw = 0.75;
        self.pitch = 0.45;
        self.distance = (mesh.radius * 1.9).clamp(8.0, 2500.0);
    }

    pub fn focus_point(&mut self, point: [f32; 3], distance: f32) {
        if point[0].is_finite() && point[1].is_finite() && point[2].is_finite() {
            self.target = point;
            self.distance = distance.clamp(2.0, 2500.0);
        }
    }
}

struct CameraBasis {
    eye: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    forward: [f32; 3],
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt();
    if len > 1e-6 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn camera_basis(state: &WldViewportState) -> CameraBasis {
    let (sy, cy) = state.yaw.sin_cos();
    let (sp, cp) = state.pitch.sin_cos();
    // Offset from target to eye in Y-up coordinates
    let offset = [
        sy * cp * state.distance,
        sp * state.distance,
        cy * cp * state.distance,
    ];
    let eye = add3(state.target, offset);
    let forward = normalize3(sub3(state.target, eye));
    let world_up = [0.0, 1.0, 0.0];
    let right = normalize3(cross3(forward, world_up));
    let up = normalize3(cross3(right, forward));
    CameraBasis {
        eye,
        right,
        up,
        forward,
    }
}

fn world_to_camera(p: [f32; 3], cam: &CameraBasis) -> [f32; 3] {
    let rel = sub3(p, cam.eye);
    [
        dot3(rel, cam.right),
        dot3(rel, cam.up),
        dot3(rel, cam.forward),
    ]
}

fn project_cam_point(c: [f32; 3], rect: Rect, focal: f32) -> Option<Pos2> {
    if c[2] <= 0.5 || !c[0].is_finite() || !c[1].is_finite() || !c[2].is_finite() {
        return None;
    }
    let inv = focal / c[2];
    let center = rect.center();
    Some(Pos2::new(center.x + c[0] * inv, center.y - c[1] * inv))
}

fn tri_bounds_outside(pts: [Pos2; 3], rect: Rect) -> bool {
    let min_x = pts[0].x.min(pts[1].x).min(pts[2].x);
    let max_x = pts[0].x.max(pts[1].x).max(pts[2].x);
    let min_y = pts[0].y.min(pts[1].y).min(pts[2].y);
    let max_y = pts[0].y.max(pts[1].y).max(pts[2].y);
    max_x < rect.min.x || min_x > rect.max.x || max_y < rect.min.y || min_y > rect.max.y
}

fn find_picked_entity(projected: &[ProjectedEntity], cursor: Pos2, radius: f32) -> Option<usize> {
    let r2 = radius * radius;
    let mut best: Option<(usize, f32)> = None;
    for (idx, ent) in projected.iter().enumerate() {
        let dx = ent.pos.x - cursor.x;
        let dy = ent.pos.y - cursor.y;
        if dx * dx + dy * dy <= r2 {
            match best {
                None => best = Some((idx, ent.cam_z)),
                Some((_, best_z)) if ent.cam_z < best_z => best = Some((idx, ent.cam_z)),
                _ => {}
            }
        }
    }
    best.map(|(idx, _)| idx)
}

fn short_class_label(class_file: &str) -> &str {
    class_file
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(class_file)
        .strip_suffix(".ecl")
        .unwrap_or_else(|| class_file.rsplit(['\\', '/']).next().unwrap_or(class_file))
}

/// Renders the interactive 3D `.wld` map preview and live entity markers onto an `egui::Painter`.
/// Returns `Some(entity_id)` when the user clicks an entity marker in the viewport.
pub fn draw_wld_viewport(
    ui: &mut egui::Ui,
    wld: &WldFile,
    mesh: &WldRenderMesh,
    textures: &WldTextureCache,
    state: &mut WldViewportState,
    selected_entity_id: Option<u32>,
    show_deleted: bool,
) -> Option<u32> {
    let desired = Vec2::new(ui.available_width().max(260.0), 300.0);
    let (rect, response) = ui.allocate_exact_size(desired, Sense::drag() | Sense::click());

    // Handle orbit (left drag), pan (right/middle drag), zoom (scroll), double-click reset
    if response.dragged_by(egui::PointerButton::Primary) {
        let delta = response.drag_delta();
        state.yaw -= delta.x * 0.008;
        state.pitch = (state.pitch + delta.y * 0.008).clamp(-1.48, 1.48);
    } else if response.dragged_by(egui::PointerButton::Secondary)
        || response.dragged_by(egui::PointerButton::Middle)
    {
        let delta = response.drag_delta();
        let cam = camera_basis(state);
        let pan_speed = (state.distance * 0.0018).max(0.05);
        state.target = add3(
            state.target,
            add3(
                mul3(cam.right, -delta.x * pan_speed),
                mul3(cam.up, delta.y * pan_speed),
            ),
        );
    }
    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.0 {
            let factor = (1.0 - scroll_y * 0.0025).clamp(0.5, 2.0);
            state.distance = (state.distance * factor).clamp(2.0, 4000.0);
        }
        if !ui.ctx().wants_keyboard_input() {
            let (dt, move_fwd, move_right, move_up) = ui.input(|i| {
                let fwd = (i.key_down(Key::W) as i8) - (i.key_down(Key::S) as i8);
                let right = (i.key_down(Key::D) as i8) - (i.key_down(Key::A) as i8);
                let up = (i.key_down(Key::E) as i8) - (i.key_down(Key::Q) as i8);
                (i.stable_dt.min(0.1), fwd, right, up)
            });
            if move_fwd != 0 || move_right != 0 || move_up != 0 {
                let cam = camera_basis(state);
                let speed = (state.distance * 0.8).max(8.0) * dt;
                state.target = add3(state.target, mul3(cam.forward, move_fwd as f32 * speed));
                state.target = add3(state.target, mul3(cam.right, move_right as f32 * speed));
                state.target[1] += move_up as f32 * speed;
                ui.ctx().request_repaint();
            }
        }
    }
    if response.double_clicked() {
        state.reset_camera(mesh);
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(20, 23, 28));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_gray(55)));

    let cam = camera_basis(state);
    let focal = rect.height().max(1.0) * 0.85;

    state.cam_verts.clear();
    state.proj_verts.clear();
    for v in &mesh.vertices {
        let c = world_to_camera(*v, &cam);
        state.cam_verts.push(c);
        state.proj_verts.push(project_cam_point(c, rect, focal));
    }

    let light_dir = normalize3([0.45, 0.78, 0.42]);
    let is_wireframe = state.shading_mode == WldShadingMode::Wireframe;
    let is_textured = state.shading_mode == WldShadingMode::Textured;
    state.draw_tris.clear();

    for tri in &mesh.triangles {
        let (i0, i1, i2) = (
            tri.indices[0] as usize,
            tri.indices[1] as usize,
            tri.indices[2] as usize,
        );
        let (Some(p0), Some(p1), Some(p2)) = (
            state.proj_verts.get(i0).copied().flatten(),
            state.proj_verts.get(i1).copied().flatten(),
            state.proj_verts.get(i2).copied().flatten(),
        ) else {
            continue;
        };
        if tri_bounds_outside([p0, p1, p2], rect) {
            continue;
        }
        let area2 = (p1.x - p0.x) * (p2.y - p0.y) - (p1.y - p0.y) * (p2.x - p0.x);
        if area2.abs() < 0.75 {
            continue;
        }
        if !is_wireframe {
            // Backface cull relative to eye using world-space normal
            let to_eye = sub3(cam.eye, mesh.vertices[i0]);
            if dot3(tri.normal, to_eye) <= 0.0 {
                continue;
            }
        }
        let avg_z =
            (state.cam_verts[i0][2] + state.cam_verts[i1][2] + state.cam_verts[i2][2]) / 3.0;
        let lambert = dot3(tri.normal, light_dir).max(0.0);

        let (tex_id, uvs, color) = if is_textured {
            if let Some(cached) = textures.get(tri.tex_slot) {
                let lit = ((0.35 + 0.65 * lambert) * 255.0).clamp(0.0, 255.0) as u8;
                let [sx, sy] = cached.uv_scale;
                let scaled_uvs = [
                    [tri.uvs[0][0] * sx, tri.uvs[0][1] * sy],
                    [tri.uvs[1][0] * sx, tri.uvs[1][1] * sy],
                    [tri.uvs[2][0] * sx, tri.uvs[2][1] * sy],
                ];
                (
                    cached.handle.id(),
                    scaled_uvs,
                    Color32::from_rgb(lit, lit, lit),
                )
            } else {
                let intensity = 0.28 + 0.72 * lambert;
                let c = Color32::from_rgb(
                    (tri.base_color[0] as f32 * intensity).clamp(0.0, 255.0) as u8,
                    (tri.base_color[1] as f32 * intensity).clamp(0.0, 255.0) as u8,
                    (tri.base_color[2] as f32 * intensity).clamp(0.0, 255.0) as u8,
                );
                (TextureId::default(), [[0.0, 0.0]; 3], c)
            }
        } else {
            let intensity = 0.28 + 0.72 * lambert;
            let c = Color32::from_rgb(
                (tri.base_color[0] as f32 * intensity).clamp(0.0, 255.0) as u8,
                (tri.base_color[1] as f32 * intensity).clamp(0.0, 255.0) as u8,
                (tri.base_color[2] as f32 * intensity).clamp(0.0, 255.0) as u8,
            );
            (TextureId::default(), [[0.0, 0.0]; 3], c)
        };

        state.draw_tris.push(DrawTri {
            avg_z,
            pts: [p0, p1, p2],
            uvs,
            color,
            tex_id,
        });
    }

    // Painter's algorithm: farthest first.
    state.draw_tris.sort_by(|a, b| b.avg_z.total_cmp(&a.avg_z));

    if is_wireframe {
        let wire_stroke = Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(110, 205, 255, 165));
        for tri in &state.draw_tris {
            painter.line_segment([tri.pts[0], tri.pts[1]], wire_stroke);
            painter.line_segment([tri.pts[1], tri.pts[2]], wire_stroke);
            painter.line_segment([tri.pts[2], tri.pts[0]], wire_stroke);
        }
    } else if !state.draw_tris.is_empty() {
        // Coalesce consecutive triangles sharing the same TextureId into batched egui::Mesh calls.
        let mut batch_tex = state.draw_tris[0].tex_id;
        let mut epaint_mesh = egui::Mesh::with_texture(batch_tex);
        for tri in &state.draw_tris {
            if tri.tex_id != batch_tex {
                painter.add(egui::Shape::mesh(epaint_mesh));
                batch_tex = tri.tex_id;
                epaint_mesh = egui::Mesh::with_texture(batch_tex);
            }
            let base = epaint_mesh.vertices.len() as u32;
            let white_uv = egui::epaint::WHITE_UV;
            for k in 0..3 {
                let uv = if batch_tex == TextureId::default() {
                    white_uv
                } else {
                    egui::pos2(tri.uvs[k][0], tri.uvs[k][1])
                };
                epaint_mesh.vertices.push(egui::epaint::Vertex {
                    pos: tri.pts[k],
                    uv,
                    color: tri.color,
                });
            }
            epaint_mesh.indices.push(base);
            epaint_mesh.indices.push(base + 1);
            epaint_mesh.indices.push(base + 2);
        }
        painter.add(egui::Shape::mesh(epaint_mesh));
    }

    // Entity position markers (read live from wld.entities)
    state.projected_entities.clear();
    let mut picked_entity_id: Option<u32> = None;
    let mut hovered_idx: Option<usize> = None;

    if state.show_entities {
        let mut selected_draw: Option<(Pos2, u32)> = None;
        for (ent_idx, ent) in wld.entities.iter().enumerate() {
            let is_deleted = (ent.flags & ENF_DELETED) != 0;
            if is_deleted && !show_deleted {
                continue;
            }
            let c = world_to_camera(ent.placement.position, &cam);
            let Some(pos) = project_cam_point(c, rect, focal) else {
                continue;
            };
            if !rect.expand(8.0).contains(pos) {
                continue;
            }
            state.projected_entities.push(ProjectedEntity {
                pos,
                cam_z: c[2],
                entity_id: ent.entity_id,
                class_file: ent_idx,
            });
            if selected_entity_id == Some(ent.entity_id) {
                selected_draw = Some((pos, ent.entity_id));
            } else {
                let col = if is_deleted {
                    Color32::from_rgba_unmultiplied(160, 80, 80, 150)
                } else {
                    Color32::from_rgba_unmultiplied(245, 195, 75, 190)
                };
                painter.circle_filled(pos, 2.5, col);
            }
        }

        if response.hovered() {
            if let Some(hover_pos) = response.hover_pos() {
                hovered_idx = find_picked_entity(&state.projected_entities, hover_pos, 10.0);
            }
        }
        if response.clicked_by(egui::PointerButton::Primary) {
            if let Some(click_pos) = response.interact_pointer_pos() {
                if let Some(hit) = find_picked_entity(&state.projected_entities, click_pos, 10.0) {
                    picked_entity_id = Some(state.projected_entities[hit].entity_id);
                }
            }
        }

        if let Some(h_idx) = hovered_idx {
            let h = &state.projected_entities[h_idx];
            if selected_entity_id != Some(h.entity_id) {
                painter.circle_stroke(
                    h.pos,
                    6.5,
                    Stroke::new(1.5_f32, Color32::from_rgb(255, 235, 130)),
                );
            }
            let cls = short_class_label(&wld.entities[h.class_file].class_file);
            painter.text(
                h.pos + Vec2::new(10.0, 2.0),
                egui::Align2::LEFT_TOP,
                format!("#{} {cls}", h.entity_id),
                egui::FontId::monospace(11.0),
                Color32::from_rgb(255, 235, 130),
            );
        }

        if let Some((pos, id)) = selected_draw {
            let hl = Color32::from_rgb(80, 245, 175);
            painter.circle_stroke(pos, 8.0, Stroke::new(2.0_f32, hl));
            painter.circle_filled(pos, 3.5, hl);
            painter.line_segment(
                [pos - Vec2::new(13.0, 0.0), pos + Vec2::new(13.0, 0.0)],
                Stroke::new(1.5_f32, hl),
            );
            painter.line_segment(
                [pos - Vec2::new(0.0, 13.0), pos + Vec2::new(0.0, 13.0)],
                Stroke::new(1.5_f32, hl),
            );
            painter.text(
                pos + Vec2::new(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                format!("#{id}"),
                egui::FontId::monospace(11.0),
                hl,
            );
        }
    }

    painter.text(
        rect.left_top() + Vec2::new(8.0, 6.0),
        egui::Align2::LEFT_TOP,
        format!(
            "LMB: orbit/pick | RMB: pan | Scroll: zoom | WASD/QE: fly | Dbl-click: reset | tris: {} | tex: {}/{} | entities: {}",
            state.draw_tris.len(),
            textures.resolved_count,
            textures.total_count,
            state.projected_entities.len()
        ),
        egui::FontId::monospace(11.0),
        Color32::from_gray(180),
    );

    picked_entity_id
}

#[cfg(test)]
mod tests {
    use super::*;
    use se1_import::wld::{
        BackdropParams, Brush, BrushMip, BrushPolygon, BrushPolygonProperties, BrushSector,
        BrushTextureLayer, EntityInstance, ShadowMapMeta, WorldInfo, RT_BRUSH,
    };
    use se1_import::{Placement3D, Plane3d};

    #[test]
    fn camera_basis_and_projection_center_target() {
        let state = WldViewportState {
            target: [5.0, 2.0, -3.0],
            yaw: 0.4,
            pitch: 0.25,
            distance: 20.0,
            shading_mode: WldShadingMode::Textured,
            show_entities: true,
            cam_verts: Vec::new(),
            proj_verts: Vec::new(),
            draw_tris: Vec::new(),
            projected_entities: Vec::new(),
        };
        let cam = camera_basis(&state);
        let target_cam = world_to_camera(state.target, &cam);
        assert!(target_cam[0].abs() < 1e-4);
        assert!(target_cam[1].abs() < 1e-4);
        assert!((target_cam[2] - 20.0).abs() < 1e-4);

        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(640.0, 480.0));
        let p = project_cam_point(target_cam, rect, 400.0).expect("projected target");
        assert!((p.x - rect.center().x).abs() < 1e-4);
        assert!((p.y - rect.center().y).abs() < 1e-4);
    }

    #[test]
    fn render_mesh_transforms_brush_and_skips_portals() {
        let make_poly = |flags: u32| BrushPolygon {
            plane_index: 0,
            color: 0xFFFFFFFF,
            flags,
            textures: [
                BrushTextureLayer::default(),
                BrushTextureLayer::default(),
                BrushTextureLayer::default(),
            ],
            properties: BrushPolygonProperties::default(),
            poly_edges: vec![0, 1, 2],
            tri_verts: vec![0, 1, 2],
            tri_elems: vec![0, 1, 2],
            shadow_map: ShadowMapMeta {
                tag: *b"LSHM",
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
            shadow_color: 0xFFFFFFFF,
        };
        let wld = WldFile {
            build_major: Some(10000),
            brush_world_info: None,
            has_brush_dict: false,
            brush_dict_entries: Vec::new(),
            brushes: vec![Brush {
                version: 14,
                mips: vec![BrushMip {
                    has_brmp: true,
                    legacy_mip_factor: None,
                    max_distance: 1000.0,
                    sectors: vec![BrushSector {
                        has_bsc_tag: true,
                        version: 3,
                        name: "S0".into(),
                        color: 0,
                        ambient: 0,
                        flags: 0,
                        flags2: 0,
                        vis_flags: 0,
                        vertices: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
                        planes: vec![Plane3d {
                            normal: [0.0, 0.0, 1.0],
                            distance: 0.0,
                        }],
                        edges: vec![[0, 1], [1, 2], [2, 0]],
                        bpo_version: 4,
                        polygons: vec![make_poly(0), make_poly(BPOF_PORTAL)],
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
            state_version: 9,
            world_info: WorldInfo {
                has_dtrs: false,
                world_name: "T".into(),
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
            entity_by_id: true,
            entities: vec![EntityInstance {
                entity_id: 1,
                class_file: "Classes\\WorldBase.ecl".into(),
                placement: Placement3D {
                    position: [10.0, 0.0, 0.0],
                    angles: [0.0; 3],
                },
                render_type: RT_BRUSH,
                physics_flags: 0,
                collision_flags: 0,
                spawn_flags: 0,
                flags: 0,
                rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                brush_index: Some(0),
                terrain_index: None,
                model: None,
                parent: None,
                properties: Vec::new(),
                has_ligh: false,
                light_layers: Vec::new(),
                trailer: se1_import::wld::EntityTrailer::Empty,
                trailer_bytes: Vec::new(),
                trailer_bytes_skipped: 0,
            }],
            has_enor: false,
            entity_order: Vec::new(),
            has_esl2: false,
            entity_sector_links: Vec::new(),
        };

        let mesh = WldRenderMesh::from_wld(&wld);
        assert_eq!(mesh.vertices.len(), 3);
        assert_eq!(mesh.triangles.len(), 1);
        assert!((mesh.bounds_min[0] - 10.0).abs() < 1e-4);
        assert!((mesh.bounds_max[0] - 12.0).abs() < 1e-4);
    }

    #[test]
    fn find_picked_entity_prefers_closest_to_camera() {
        let projected = vec![
            ProjectedEntity {
                pos: Pos2::new(100.0, 100.0),
                cam_z: 50.0,
                entity_id: 1,
                class_file: 0,
            },
            ProjectedEntity {
                pos: Pos2::new(102.0, 101.0),
                cam_z: 18.0,
                entity_id: 2,
                class_file: 0,
            },
            ProjectedEntity {
                pos: Pos2::new(200.0, 200.0),
                cam_z: 5.0,
                entity_id: 3,
                class_file: 0,
            },
        ];
        assert_eq!(
            find_picked_entity(&projected, Pos2::new(101.0, 100.0), 10.0)
                .map(|i| projected[i].entity_id),
            Some(2)
        );
        assert_eq!(
            find_picked_entity(&projected, Pos2::new(0.0, 0.0), 10.0),
            None
        );
    }
}
