use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use se1_import::mdl::MdlFile;

/// Interactive camera and render state for the lightweight `.mdl` viewport.
#[derive(Debug, Clone)]
pub struct MdlViewportState {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub wireframe: bool,
    pub shaded: bool,
    pub frame_index: usize,
    pub mip_index: usize,
    pub selected_anim: usize,
    pub playing: bool,
    pub anim_cursor: usize,
    pub anim_time_accum: f32,
}

impl Default for MdlViewportState {
    fn default() -> Self {
        Self {
            yaw: 0.6,
            pitch: 0.35,
            zoom: 1.0,
            wireframe: false,
            shaded: true,
            frame_index: 0,
            mip_index: 0,
            selected_anim: 0,
            playing: false,
            anim_cursor: 0,
            anim_time_accum: 0.0,
        }
    }
}

impl MdlViewportState {
    pub fn reset_camera(&mut self) {
        self.yaw = 0.6;
        self.pitch = 0.35;
        self.zoom = 1.0;
    }

    #[cfg(test)]
    pub fn reset_animation(&mut self) {
        self.selected_anim = 0;
        self.playing = false;
        self.anim_cursor = 0;
        self.anim_time_accum = 0.0;
        self.frame_index = 0;
    }

    pub fn sync_frame_from_anim(&mut self, mdl: &MdlFile) {
        if mdl.frame_count <= 0 {
            self.frame_index = 0;
            return;
        }
        let max_frame = (mdl.frame_count as usize) - 1;
        if let Some(seq) = mdl.anim.animations.get(self.selected_anim) {
            if !seq.frame_indices.is_empty() {
                self.anim_cursor = self.anim_cursor.min(seq.frame_indices.len() - 1);
                let target = seq.frame_indices[self.anim_cursor].max(0) as usize;
                self.frame_index = target.min(max_frame);
                return;
            }
        }
        self.frame_index = self.frame_index.min(max_frame);
    }

    pub fn select_animation(&mut self, anim_idx: usize, mdl: &MdlFile) {
        self.selected_anim = anim_idx;
        self.anim_cursor = 0;
        self.anim_time_accum = 0.0;
        self.sync_frame_from_anim(mdl);
    }

    /// Advances playback by `dt` seconds. Returns `Some(wait_secs)` until the next frame
    /// transition while playing, or `None` if paused / not playable.
    pub fn advance_animation(&mut self, mdl: &MdlFile, dt: f32) -> Option<f32> {
        if !self.playing || mdl.frame_count <= 1 {
            self.playing = false;
            return None;
        }
        let Some(seq) = mdl.anim.animations.get(self.selected_anim) else {
            self.playing = false;
            return None;
        };
        if seq.frame_indices.len() <= 1 {
            self.playing = false;
            return None;
        }
        let spf = if seq.secs_per_frame.is_finite() && seq.secs_per_frame > 0.0 {
            seq.secs_per_frame
        } else {
            0.1
        };
        let dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.5)
        } else {
            0.0
        };
        self.anim_time_accum += dt;
        if self.anim_time_accum >= spf {
            let steps = (self.anim_time_accum / spf).floor() as usize;
            self.anim_time_accum -= steps as f32 * spf;
            self.anim_cursor = (self.anim_cursor + steps) % seq.frame_indices.len();
        }
        self.sync_frame_from_anim(mdl);
        Some((spf - self.anim_time_accum).max(0.004))
    }
}

/// Transforms a model-space point centered at the origin into view space (yaw around Y, pitch around X).
pub fn rotate_view(p: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let x1 = p[0] * cy + p[2] * sy;
    let z1 = -p[0] * sy + p[2] * cy;

    let (sp, cp) = pitch.sin_cos();
    let y2 = p[1] * cp - z1 * sp;
    let z2 = p[1] * sp + z1 * cp;
    [x1, y2, z2]
}

/// Projects a view-space point onto a 2D canvas rectangle.
pub fn project_point(v: [f32; 3], rect: Rect, scale: f32, cam_dist: f32) -> Pos2 {
    let z = cam_dist - v[2];
    let inv = if z.abs() > 1e-4 { cam_dist / z } else { 1.0 };
    let center = rect.center();
    Pos2::new(center.x + v[0] * scale * inv, center.y - v[1] * scale * inv)
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt();
    if len > 1e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// Renders an interactive orbit/zoom preview of `mdl` directly onto an `egui::Painter` canvas.
pub fn draw_mdl_viewport(ui: &mut egui::Ui, mdl: &MdlFile, state: &mut MdlViewportState) {
    let desired = ui.available_size().max(Vec2::new(200.0, 260.0));
    let (rect, response) = ui.allocate_exact_size(desired, Sense::drag() | Sense::click());

    if response.dragged() {
        let delta = response.drag_delta();
        state.yaw += delta.x * 0.01;
        state.pitch = (state.pitch + delta.y * 0.01).clamp(-1.45, 1.45);
    }
    if response.hovered() {
        let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll_y.abs() > 0.0 {
            let factor = (1.0 + scroll_y * 0.002).clamp(0.5, 2.0);
            state.zoom = (state.zoom * factor).clamp(0.2, 8.0);
        }
    }
    if response.double_clicked() {
        state.reset_camera();
    }

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(24, 27, 32));
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, Color32::from_gray(55)));

    let Some(mip) = mdl.mips.get(state.mip_index) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No mip geometry available",
            egui::FontId::proportional(14.0),
            Color32::LIGHT_GRAY,
        );
        return;
    };

    let Ok(positions) = mdl.frame_positions(state.frame_index) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No vertex frame data available",
            egui::FontId::proportional(14.0),
            Color32::LIGHT_GRAY,
        );
        return;
    };
    if positions.is_empty() {
        return;
    }

    let mut min = positions[0];
    let mut max = positions[0];
    for p in &positions[1..] {
        for a in 0..3 {
            min[a] = min[a].min(p[a]);
            max[a] = max[a].max(p[a]);
        }
    }
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let extent = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let radius =
        (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt() * 0.5;
    let radius = if radius > 1e-5 { radius } else { 1.0 };

    let min_dim = rect.width().min(rect.height()).max(1.0);
    let scale = (min_dim * 0.36 * state.zoom) / radius;
    let cam_dist = radius * 3.5;

    let view_verts: Vec<[f32; 3]> = positions
        .iter()
        .map(|p| rotate_view(sub3(*p, center), state.yaw, state.pitch))
        .collect();
    let proj_verts: Vec<Pos2> = view_verts
        .iter()
        .map(|v| project_point(*v, rect, scale, cam_dist))
        .collect();

    let light_dir = normalize3([0.45, 0.7, 0.55]);

    let mut tris: Vec<(f32, [Pos2; 3], Color32)> = Vec::with_capacity(mip.polygons.len());
    for poly in &mip.polygons {
        if poly.vertices.len() < 3 {
            continue;
        }
        let i0 = poly.vertices[0].0;
        if i0 < 0 || i0 as usize >= view_verts.len() {
            continue;
        }
        for k in 2..poly.vertices.len() {
            let i1 = poly.vertices[k - 1].0;
            let i2 = poly.vertices[k].0;
            if i1 < 0 || i2 < 0 {
                continue;
            }
            let (i0u, i1u, i2u) = (i0 as usize, i1 as usize, i2 as usize);
            if i1u >= view_verts.len() || i2u >= view_verts.len() {
                continue;
            }

            let v0 = view_verts[i0u];
            let v1 = view_verts[i1u];
            let v2 = view_verts[i2u];
            let normal = normalize3(cross3(sub3(v1, v0), sub3(v2, v0)));

            // Backface cull in view space (camera looks toward -Z, front faces point +Z).
            if state.shaded && normal[2] < 0.0 {
                continue;
            }

            let lambert = dot3(normal, light_dir).max(0.0);
            let intensity = 0.25 + 0.75 * lambert;
            let r = (180.0 * intensity).clamp(0.0, 255.0) as u8;
            let g = (195.0 * intensity).clamp(0.0, 255.0) as u8;
            let b = (210.0 * intensity).clamp(0.0, 255.0) as u8;
            let avg_z = (v0[2] + v1[2] + v2[2]) / 3.0;
            tris.push((
                avg_z,
                [proj_verts[i0u], proj_verts[i1u], proj_verts[i2u]],
                Color32::from_rgb(r, g, b),
            ));
        }
    }

    // Painter's algorithm: farthest first.
    tris.sort_by(|a, b| a.0.total_cmp(&b.0));

    let wire_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(110, 210, 255, 190));
    let edge_stroke = if state.wireframe {
        wire_stroke
    } else {
        Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(20, 25, 32, 90))
    };

    for (_, pts, color) in &tris {
        if state.shaded {
            painter.add(Shape::convex_polygon(pts.to_vec(), *color, edge_stroke));
        } else if state.wireframe {
            painter.line_segment([pts[0], pts[1]], wire_stroke);
            painter.line_segment([pts[1], pts[2]], wire_stroke);
            painter.line_segment([pts[2], pts[0]], wire_stroke);
        }
    }

    painter.text(
        rect.left_top() + Vec2::new(8.0, 6.0),
        egui::Align2::LEFT_TOP,
        format!(
            "Drag: orbit | Scroll: zoom ({:.2}x) | Double-click: reset | Drawn tris: {}",
            state.zoom,
            tris.len()
        ),
        egui::FontId::monospace(11.0),
        Color32::from_gray(175),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rotate_view_identity_and_preserves_length() {
        let p = [1.5, -2.0, 3.0];
        let id = rotate_view(p, 0.0, 0.0);
        for a in 0..3 {
            assert!((p[a] - id[a]).abs() < 1e-6);
        }
        let rot = rotate_view(p, 0.8, -0.4);
        let len_orig = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        let len_rot = (rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2]).sqrt();
        assert!((len_orig - len_rot).abs() < 1e-5);
    }

    #[test]
    fn test_project_point_centers_origin() {
        let rect = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(400.0, 300.0));
        let p = project_point([0.0, 0.0, 0.0], rect, 100.0, 5.0);
        assert!((p.x - rect.center().x).abs() < 1e-5);
        assert!((p.y - rect.center().y).abs() < 1e-5);
    }

    fn sample_animated_mdl() -> MdlFile {
        use se1_import::mdl::{
            encode_animated_v10, parse_obj, AnimatedMdlInput, MDL_FLAG_16BIT_VERTICES,
        };
        use se1_import::AnimSequence;

        let obj = "\
v 0.0 0.0 0.0
v 1.0 0.0 0.0
v 0.0 1.0 0.0
vt 0.0 0.0
vt 1.0 0.0
vt 0.0 1.0
f 1/1 2/2 3/3
";
        let base_mesh = parse_obj(obj).unwrap();
        let f0 = base_mesh.positions.clone();
        let f1 = f0.iter().map(|p| [p[0], p[1] + 0.5, p[2]]).collect();
        let f2 = f0.iter().map(|p| [p[0], p[1] + 1.0, p[2]]).collect();

        let input = AnimatedMdlInput {
            mex_width: 64,
            mex_height: 64,
            model_flags: MDL_FLAG_16BIT_VERTICES,
            shadow_quality: 0,
            mip_flags: 0x3,
            surface_name: "Default".to_string(),
            base_mesh,
            frames: vec![f0, f1, f2],
            animations: vec![
                AnimSequence {
                    name: "WALK".to_string(),
                    secs_per_frame: 0.1,
                    frame_indices: vec![0, 1, 2, 1],
                },
                AnimSequence {
                    name: "IDLE".to_string(),
                    secs_per_frame: 0.1,
                    frame_indices: vec![0],
                },
            ],
            collision_boxes: Vec::new(),
            collide_as_cube: false,
            attachments: Vec::new(),
            surfaces: Vec::new(),
            col_diffuse: 0xFFFF_FFFF,
            col_reflections: 0xFFFF_FFFF,
            col_specular: 0xFFFF_FFFF,
            col_bump: 0xFFFF_FFFF,
        };
        let bytes = encode_animated_v10(&input).unwrap();
        MdlFile::parse(&bytes).unwrap()
    }

    #[test]
    fn test_animation_playback_stepping_and_wrapping() {
        let mdl = sample_animated_mdl();
        let mut state = MdlViewportState::default();
        state.sync_frame_from_anim(&mdl);

        // Paused state must not advance or request repaints.
        assert_eq!(state.advance_animation(&mdl, 0.25), None);
        assert_eq!(state.anim_cursor, 0);
        assert_eq!(state.frame_index, 0);

        // Play WALK: [0, 1, 2, 1] at 0.1s/frame.
        state.playing = true;
        assert!(state.advance_animation(&mdl, 0.04).is_some());
        assert_eq!(state.anim_cursor, 0);
        assert_eq!(state.frame_index, 0);

        assert!(state.advance_animation(&mdl, 0.07).is_some());
        assert_eq!(state.anim_cursor, 1);
        assert_eq!(state.frame_index, 1);

        // Advance two frames -> wraps through 2 to cursor 3 (model frame 1).
        assert!(state.advance_animation(&mdl, 0.20).is_some());
        assert_eq!(state.anim_cursor, 3);
        assert_eq!(state.frame_index, 1);

        // Wrap back to cursor 0 (model frame 0).
        assert!(state.advance_animation(&mdl, 0.10).is_some());
        assert_eq!(state.anim_cursor, 0);
        assert_eq!(state.frame_index, 0);

        // Selecting 1-frame IDLE resets cursor/time and stops playback on advance.
        state.select_animation(1, &mdl);
        assert_eq!(state.selected_anim, 1);
        assert_eq!(state.anim_cursor, 0);
        assert_eq!(state.anim_time_accum, 0.0);
        assert_eq!(state.frame_index, 0);
        assert_eq!(state.advance_animation(&mdl, 0.1), None);
        assert!(!state.playing);

        // Reset clears everything cleanly.
        state.playing = true;
        state.anim_cursor = 2;
        state.anim_time_accum = 0.05;
        state.frame_index = 2;
        state.reset_animation();
        assert_eq!(state.selected_anim, 0);
        assert!(!state.playing);
        assert_eq!(state.anim_cursor, 0);
        assert_eq!(state.anim_time_accum, 0.0);
        assert_eq!(state.frame_index, 0);
    }
}
