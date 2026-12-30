//! Asset decoding: `.tex` images and animated `.mdl` meshes prepared for GPU upload.

use std::collections::HashMap;

use se1_import::mdl::MdlFile;
use se1_import::tex::TexFile;
use se1_import::wld::ModelObjectRef;

use crate::math::Vec3;
use crate::vfs::Vfs;

/// Surface rendering flag: invisible surface (skip rendering).
const SURFACE_INVISIBLE: u32 = 0x0000_0008;
/// Upper bound on uploaded animation steps per model to keep GPU buffers small.
const MAX_ANIM_STEPS: usize = 512;

/// Decoded mip-0 RGBA texture.
#[derive(Debug, Clone)]
pub struct TextureImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Multiplier converting normalized SE1 brush UVs into repeat-space texture coordinates.
    pub uv_scale: [f32; 2],
}

pub fn load_texture(vfs: &Vfs, path: &str) -> Option<TextureImage> {
    let bytes = vfs.read(path)?;
    let tex = TexFile::parse(&bytes).ok()?;
    let (width, height, rgba) = tex.decode_mip0_rgba(0).ok()??;
    if width == 0 || height == 0 {
        return None;
    }
    let uv_scale = match tex.meta.as_ref() {
        Some(m) if m.mex_width > 0 && m.mex_height > 0 => {
            [1024.0 / m.mex_width as f32, 1024.0 / m.mex_height as f32]
        }
        _ => [1.0, 1.0],
    };
    Some(TextureImage {
        width,
        height,
        rgba,
        uv_scale,
    })
}

/// Range of uploaded animation steps belonging to a single named clip.
#[derive(Debug, Clone)]
pub struct AnimClip {
    pub name: String,
    pub start_step: usize,
    pub step_count: usize,
    pub secs_per_frame: f32,
}

/// Triangle-expanded model mesh with one position set per animation step.
#[derive(Debug, Clone)]
pub struct ModelMesh {
    /// Per expanded vertex texture coordinates (normalized by the model mapping size).
    pub uvs: Vec<[f32; 2]>,
    /// `frames[step][vertex]` model-space positions for each step of the chosen sequence.
    pub frames: Vec<Vec<[f32; 3]>>,
    pub secs_per_frame: f32,
    pub sequence_name: String,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub center: Vec3,
    pub radius: f32,
    pub clips: Vec<AnimClip>,
}

impl ModelMesh {
    pub fn vertex_count(&self) -> usize {
        self.uvs.len()
    }

    pub fn find_clip(&self, name: &str) -> Option<usize> {
        let target = name.to_ascii_lowercase();
        self.clips
            .iter()
            .position(|c| c.name.to_ascii_lowercase() == target)
            .or_else(|| {
                self.clips
                    .iter()
                    .position(|c| c.name.to_ascii_lowercase().contains(&target))
            })
    }
}

/// Picks the animation sequence index: the entity's current animation when valid, otherwise an
/// idle/stand-like sequence, otherwise the first sequence.
pub fn pick_sequence(mdl: &MdlFile, current_anim: i32) -> Option<usize> {
    let anims = &mdl.anim.animations;
    if anims.is_empty() {
        return None;
    }
    if current_anim >= 0 && (current_anim as usize) < anims.len() {
        return Some(current_anim as usize);
    }
    let idle = anims.iter().position(|a| {
        let n = a.name.to_ascii_lowercase();
        n.contains("idle") || n.contains("stand") || n.contains("default")
    });
    Some(idle.unwrap_or(0))
}

fn extract_mip0_topology(mdl: &MdlFile) -> Option<(Vec<u32>, Vec<[f32; 2]>)> {
    let mip = mdl.mips.first()?;
    let vcount = mdl.vertex_count as usize;
    let mw = if mdl.mex_width > 0 {
        mdl.mex_width as f32
    } else {
        1.0
    };
    let mh = if mdl.mex_height > 0 {
        mdl.mex_height as f32
    } else {
        1.0
    };

    let mut corner_vertex: Vec<u32> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    for poly in &mip.polygons {
        if poly.vertices.len() < 3 {
            continue;
        }
        if let Some(srf) = mip.surfaces.get(poly.surface_index.max(0) as usize) {
            if (srf.rendering_flags & SURFACE_INVISIBLE) != 0 {
                continue;
            }
        }
        let valid = poly.vertices.iter().all(|&(mv, tv)| {
            mv >= 0 && (mv as usize) < vcount && tv >= 0 && (tv as usize) < mip.tex_vertices.len()
        });
        if !valid {
            continue;
        }
        for i in 2..poly.vertices.len() {
            for &(mv, tv) in &[poly.vertices[0], poly.vertices[i - 1], poly.vertices[i]] {
                let t = &mip.tex_vertices[tv as usize];
                corner_vertex.push(mv as u32);
                uvs.push([t.uv_mex[0] as f32 / mw, t.uv_mex[1] as f32 / mh]);
            }
        }
    }
    if corner_vertex.is_empty() {
        return None;
    }
    Some((corner_vertex, uvs))
}

fn compute_bounds(pts: &[[f32; 3]]) -> (Vec3, Vec3, Vec3, f32) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for p in pts {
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
    let ext = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let radius = (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]).sqrt() * 0.5;
    (min, max, center, radius.max(0.1))
}

fn push_cached_frames(
    mdl: &MdlFile,
    corner_vertex: &[u32],
    frame_ids: &[usize],
    cache: &mut HashMap<usize, Vec<[f32; 3]>>,
    frames: &mut Vec<Vec<[f32; 3]>>,
) -> Option<()> {
    for &fid in frame_ids {
        if let Some(f) = cache.get(&fid) {
            frames.push(f.clone());
            continue;
        }
        let positions = mdl.frame_positions(fid).ok()?;
        let expanded: Vec<[f32; 3]> = corner_vertex
            .iter()
            .map(|&i| positions[i as usize])
            .collect();
        cache.insert(fid, expanded.clone());
        frames.push(expanded);
    }
    Some(())
}

/// Builds a GPU-ready mesh from mip 0 of `mdl` for the selected animation sequence.
pub fn build_model_mesh(mdl: &MdlFile, current_anim: i32) -> Option<ModelMesh> {
    let (corner_vertex, uvs) = extract_mip0_topology(mdl)?;

    let seq = pick_sequence(mdl, current_anim);
    let (frame_ids, secs_per_frame, sequence_name): (Vec<usize>, f32, String) = match seq {
        Some(i) => {
            let a = &mdl.anim.animations[i];
            let ids: Vec<usize> = a
                .frame_indices
                .iter()
                .filter(|&&f| f >= 0 && f < mdl.frame_count)
                .take(MAX_ANIM_STEPS)
                .map(|&f| f as usize)
                .collect();
            (ids, a.secs_per_frame, a.name.clone())
        }
        None => (Vec::new(), 0.1, String::new()),
    };
    let frame_ids = if frame_ids.is_empty() {
        vec![0usize]
    } else {
        frame_ids
    };

    let mut cache: HashMap<usize, Vec<[f32; 3]>> = HashMap::new();
    let mut frames = Vec::with_capacity(frame_ids.len());
    push_cached_frames(mdl, &corner_vertex, &frame_ids, &mut cache, &mut frames)?;

    let secs_per_frame = if secs_per_frame > 1e-4 {
        secs_per_frame
    } else {
        0.1
    };
    let (bounds_min, bounds_max, center, radius) = compute_bounds(&frames[0]);
    let clips = vec![AnimClip {
        name: sequence_name.clone(),
        start_step: 0,
        step_count: frames.len(),
        secs_per_frame,
    }];

    Some(ModelMesh {
        uvs,
        frames,
        secs_per_frame,
        sequence_name,
        bounds_min,
        bounds_max,
        center,
        radius,
        clips,
    })
}

/// Builds a GPU-ready mesh containing multiple named animation clips from mip 0 of `mdl`.
pub fn build_multi_clip_mesh(mdl: &MdlFile, clip_names: &[&str]) -> Option<ModelMesh> {
    let (corner_vertex, uvs) = extract_mip0_topology(mdl)?;
    let anims = &mdl.anim.animations;

    let mut cache: HashMap<usize, Vec<[f32; 3]>> = HashMap::new();
    let mut frames: Vec<Vec<[f32; 3]>> = Vec::new();
    let mut clips: Vec<AnimClip> = Vec::new();

    for &requested_name in clip_names {
        let target = requested_name.to_ascii_lowercase();
        let matched = anims
            .iter()
            .position(|a| a.name.to_ascii_lowercase() == target)
            .or_else(|| {
                anims
                    .iter()
                    .position(|a| a.name.to_ascii_lowercase().contains(&target))
            });
        let Some(seq_idx) = matched else {
            continue;
        };
        let a = &anims[seq_idx];
        let ids: Vec<usize> = a
            .frame_indices
            .iter()
            .filter(|&&f| f >= 0 && f < mdl.frame_count)
            .take(MAX_ANIM_STEPS)
            .map(|&f| f as usize)
            .collect();
        if ids.is_empty() {
            continue;
        }
        let start_step = frames.len();
        if push_cached_frames(mdl, &corner_vertex, &ids, &mut cache, &mut frames).is_none() {
            frames.truncate(start_step);
            continue;
        }
        let step_count = frames.len() - start_step;
        if step_count == 0 {
            continue;
        }
        let secs_per_frame = if a.secs_per_frame > 1e-4 {
            a.secs_per_frame
        } else {
            0.1
        };
        clips.push(AnimClip {
            name: requested_name.to_string(),
            start_step,
            step_count,
            secs_per_frame,
        });
    }

    if clips.is_empty() || frames.is_empty() {
        let seq = pick_sequence(mdl, -1);
        let (frame_ids, secs_per_frame, name): (Vec<usize>, f32, String) = match seq {
            Some(i) => {
                let a = &anims[i];
                let ids: Vec<usize> = a
                    .frame_indices
                    .iter()
                    .filter(|&&f| f >= 0 && f < mdl.frame_count)
                    .take(MAX_ANIM_STEPS)
                    .map(|&f| f as usize)
                    .collect();
                (ids, a.secs_per_frame, a.name.clone())
            }
            None => (Vec::new(), 0.1, String::new()),
        };
        let frame_ids = if frame_ids.is_empty() {
            vec![0usize]
        } else {
            frame_ids
        };
        frames.clear();
        clips.clear();
        push_cached_frames(mdl, &corner_vertex, &frame_ids, &mut cache, &mut frames)?;
        let secs_per_frame = if secs_per_frame > 1e-4 {
            secs_per_frame
        } else {
            0.1
        };
        clips.push(AnimClip {
            name,
            start_step: 0,
            step_count: frames.len(),
            secs_per_frame,
        });
    }

    let secs_per_frame = clips.first().map(|c| c.secs_per_frame).unwrap_or(0.1);
    let sequence_name = clips.first().map(|c| c.name.clone()).unwrap_or_default();
    let bounds_step = clips
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("IDLE"))
        .map(|c| c.start_step)
        .unwrap_or(0);
    let (bounds_min, bounds_max, center, radius) = compute_bounds(&frames[bounds_step]);

    Some(ModelMesh {
        uvs,
        frames,
        secs_per_frame,
        sequence_name,
        bounds_min,
        bounds_max,
        center,
        radius,
        clips,
    })
}

/// Resolves the diffuse texture path for a model entity: explicit entity texture first, then a
/// same-named `.tex` next to the `.mdl`.
pub fn model_texture_path(vfs: &Vfs, model: &ModelObjectRef) -> Option<String> {
    if let Some(t) = model.textures.first() {
        if !t.texture_file.is_empty() && vfs.contains(&t.texture_file) {
            return Some(t.texture_file.clone());
        }
    }
    let sibling = match model.model_file.rsplit_once('.') {
        Some((stem, _)) => format!("{stem}.tex"),
        None => return None,
    };
    vfs.contains(&sibling).then_some(sibling)
}

/// Selects the two uploaded steps and blend factor for animation time `t` (seconds).
pub fn frame_pair(t: f32, secs_per_frame: f32, steps: usize) -> (usize, usize, f32) {
    if steps <= 1 || secs_per_frame <= 0.0 || !t.is_finite() {
        return (0, 0, 0.0);
    }
    let pos = (t / secs_per_frame).rem_euclid(steps as f32);
    let a = (pos.floor() as usize).min(steps - 1);
    let b = (a + 1) % steps;
    (a, b, pos - pos.floor())
}

/// Selects two uploaded steps and blend factor within a clip range.
/// When `looping` is false, holds on the final frame of the clip.
pub fn frame_pair_in_clip(
    t: f32,
    secs_per_frame: f32,
    start_step: usize,
    steps: usize,
    looping: bool,
) -> (usize, usize, f32) {
    if steps <= 1 || secs_per_frame <= 0.0 || !t.is_finite() {
        return (start_step, start_step, 0.0);
    }
    if looping {
        let pos = (t / secs_per_frame).rem_euclid(steps as f32);
        let a = (pos.floor() as usize).min(steps - 1);
        let b = (a + 1) % steps;
        (start_step + a, start_step + b, pos - pos.floor())
    } else {
        let pos = (t / secs_per_frame).max(0.0);
        if pos >= (steps - 1) as f32 {
            let last = start_step + steps - 1;
            (last, last, 0.0)
        } else {
            let a = pos.floor() as usize;
            (start_step + a, start_step + a + 1, pos - pos.floor())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_pair_wraps_and_interpolates() {
        assert_eq!(frame_pair(0.0, 0.1, 1), (0, 0, 0.0));
        let (a, b, f) = frame_pair(0.25, 0.1, 4);
        assert_eq!((a, b), (2, 3));
        assert!((f - 0.5).abs() < 1e-4);
        let (a, b, _) = frame_pair(0.35, 0.1, 4);
        assert_eq!((a, b), (3, 0));
        let (a, _, _) = frame_pair(0.45, 0.1, 4);
        assert_eq!(a, 0);
        assert_eq!(frame_pair(f32::NAN, 0.1, 4), (0, 0, 0.0));
    }

    #[test]
    fn frame_pair_in_clip_loops_and_clamps() {
        // Invalid / single-step edge cases.
        assert_eq!(frame_pair_in_clip(0.5, 0.1, 10, 1, true), (10, 10, 0.0));
        assert_eq!(
            frame_pair_in_clip(f32::NAN, 0.1, 10, 4, false),
            (10, 10, 0.0)
        );
        assert_eq!(frame_pair_in_clip(0.2, 0.0, 10, 4, true), (10, 10, 0.0));

        // Looping wraps within [start_step, start_step + steps).
        let (a, b, f) = frame_pair_in_clip(0.25, 0.1, 10, 4, true);
        assert_eq!((a, b), (12, 13));
        assert!((f - 0.5).abs() < 1e-4);
        let (a, b, _) = frame_pair_in_clip(0.35, 0.1, 10, 4, true);
        assert_eq!((a, b), (13, 10));
        let (a, b, _) = frame_pair_in_clip(0.45, 0.1, 10, 4, true);
        assert_eq!((a, b), (10, 11));

        // Non-looping interpolates then holds on final frame (start_step + steps - 1).
        let (a, b, f) = frame_pair_in_clip(0.15, 0.1, 10, 4, false);
        assert_eq!((a, b), (11, 12));
        assert!((f - 0.5).abs() < 1e-4);
        assert_eq!(frame_pair_in_clip(0.30, 0.1, 10, 4, false), (13, 13, 0.0));
        assert_eq!(frame_pair_in_clip(9.9, 0.1, 10, 4, false), (13, 13, 0.0));
        assert_eq!(frame_pair_in_clip(-0.5, 0.1, 10, 4, false), (10, 11, 0.0));
    }
}
