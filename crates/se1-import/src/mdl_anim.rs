//! Multi-frame animated `.mdl` (V010) encoder, manifest format, and bundle exporter.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use crate::json_mini::{parse_json, to_json_pretty, JsonValue};
use crate::mdl::{Attachment, CollisionBox, MdlFile, MDL_FLAG_16BIT_VERTICES};
use crate::mdl_encode::{
    compute_vertex_normals_from, encode_av17_normal, parse_obj, parse_obj_positions, ObjMesh,
};
use crate::{write_anim_data, AnimData, AnimSequence, Error, Result, Writer};

/// Surface material and visibility metadata for V010 `.mdl` encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceSpec {
    pub name: String,
    pub shading_type: i32,
    pub translucency_type: i32,
    pub rendering_flags: u32,
    pub surface_color: u32,
    pub col_diffuse: u32,
    pub col_reflections: u32,
    pub col_specular: u32,
    pub col_bump: u32,
    pub on_color_mask: u32,
    pub off_color_mask: u32,
}

impl SurfaceSpec {
    pub fn with_name(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

impl Default for SurfaceSpec {
    fn default() -> Self {
        Self {
            name: "Default".to_string(),
            shading_type: 1,              // Matte / Gouraud
            translucency_type: 0,         // Opaque
            rendering_flags: 0x0000_40A0, // depth write | new format | diffuse layer
            surface_color: 0xFFFF_FFFF,
            col_diffuse: 0xFFFF_FFFF,
            col_reflections: 0xFFFF_FFFF,
            col_specular: 0xFFFF_FFFF,
            col_bump: 0xFFFF_FFFF,
            on_color_mask: 0x4000_0000,
            off_color_mask: 0x8000_0000,
        }
    }
}

/// JSON manifest describing a multi-frame animated `.mdl` bundle.
#[derive(Debug, Clone, PartialEq)]
pub struct MdlManifest {
    pub version: u32,
    pub mex_width: i32,
    pub mex_height: i32,
    pub model_flags: u32,
    pub shadow_quality: i32,
    pub mip_flags: u32,
    pub surface_name: String,
    pub frames: Vec<String>,
    pub animations: Vec<AnimSequence>,
    pub collision_boxes: Vec<CollisionBox>,
    pub collide_as_cube: bool,
    pub attachments: Vec<Attachment>,
    pub surfaces: Vec<SurfaceSpec>,
    pub col_diffuse: u32,
    pub col_reflections: u32,
    pub col_specular: u32,
    pub col_bump: u32,
}

impl Default for MdlManifest {
    fn default() -> Self {
        Self {
            version: 1,
            mex_width: 256,
            mex_height: 256,
            model_flags: MDL_FLAG_16BIT_VERTICES,
            shadow_quality: 0,
            mip_flags: 0x3, // patches | attached models visible
            surface_name: "Default".to_string(),
            frames: Vec::new(),
            animations: Vec::new(),
            collision_boxes: Vec::new(),
            collide_as_cube: false,
            attachments: Vec::new(),
            surfaces: Vec::new(),
            col_diffuse: 0xFFFF_FFFF,
            col_reflections: 0xFFFF_FFFF,
            col_specular: 0xFFFF_FFFF,
            col_bump: 0xFFFF_FFFF,
        }
    }
}

/// In-memory multi-frame `.mdl` V010 encoder input.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimatedMdlInput {
    pub mex_width: i32,
    pub mex_height: i32,
    pub model_flags: u32,
    pub shadow_quality: i32,
    pub mip_flags: u32,
    pub surface_name: String,
    pub base_mesh: ObjMesh,
    /// Per-frame 3D vertex positions (each entry must have length `base_mesh.positions.len()`).
    pub frames: Vec<Vec<[f32; 3]>>,
    pub animations: Vec<AnimSequence>,
    pub collision_boxes: Vec<CollisionBox>,
    pub collide_as_cube: bool,
    pub attachments: Vec<Attachment>,
    pub surfaces: Vec<SurfaceSpec>,
    pub col_diffuse: u32,
    pub col_reflections: u32,
    pub col_specular: u32,
    pub col_bump: u32,
}

impl Default for AnimatedMdlInput {
    fn default() -> Self {
        Self {
            mex_width: 256,
            mex_height: 256,
            model_flags: MDL_FLAG_16BIT_VERTICES,
            shadow_quality: 0,
            mip_flags: 0x3,
            surface_name: "Default".to_string(),
            base_mesh: ObjMesh {
                positions: Vec::new(),
                uvs: Vec::new(),
                triangles: Vec::new(),
                triangle_materials: Vec::new(),
            },
            frames: Vec::new(),
            animations: Vec::new(),
            collision_boxes: Vec::new(),
            collide_as_cube: false,
            attachments: Vec::new(),
            surfaces: Vec::new(),
            col_diffuse: 0xFFFF_FFFF,
            col_reflections: 0xFFFF_FFFF,
            col_specular: 0xFFFF_FFFF,
            col_bump: 0xFFFF_FFFF,
        }
    }
}

fn json_u32(v: &JsonValue, field: &str) -> Result<u32> {
    let n = v.as_u64().ok_or_else(|| {
        Error::new(
            0,
            format!("manifest field '{field}' must be a non-negative integer"),
        )
    })?;
    u32::try_from(n).map_err(|_| Error::new(0, format!("manifest field '{field}' overflows u32")))
}

fn json_i32(v: &JsonValue, field: &str) -> Result<i32> {
    let n = v
        .as_i64()
        .ok_or_else(|| Error::new(0, format!("manifest field '{field}' must be an integer")))?;
    i32::try_from(n).map_err(|_| Error::new(0, format!("manifest field '{field}' overflows i32")))
}

fn json_f32(v: &JsonValue, field: &str) -> Result<f32> {
    let n = v
        .as_f64()
        .ok_or_else(|| Error::new(0, format!("manifest field '{field}' must be a number")))?
        as f32;
    if !n.is_finite() {
        return Err(Error::new(
            0,
            format!("manifest field '{field}' must be finite"),
        ));
    }
    Ok(n)
}

fn json_vec3(v: &JsonValue, field: &str) -> Result<[f32; 3]> {
    let arr = v.as_array().ok_or_else(|| {
        Error::new(
            0,
            format!("manifest field '{field}' must be a 3-element array"),
        )
    })?;
    if arr.len() != 3 {
        return Err(Error::new(
            0,
            format!("manifest field '{field}' must have length 3"),
        ));
    }
    Ok([
        json_f32(&arr[0], field)?,
        json_f32(&arr[1], field)?,
        json_f32(&arr[2], field)?,
    ])
}

fn j_vec3(v: [f32; 3]) -> JsonValue {
    JsonValue::Array(v.iter().map(|&x| JsonValue::Number(x as f64)).collect())
}

fn j_num_u32(v: u32) -> JsonValue {
    JsonValue::Number(v as f64)
}

fn j_num_i32(v: i32) -> JsonValue {
    JsonValue::Number(v as f64)
}

impl MdlManifest {
    /// Serializes this manifest to pretty-printed JSON.
    pub fn to_json(&self) -> String {
        let mut entries = vec![
            ("version".to_string(), j_num_u32(self.version)),
            ("mex_width".to_string(), j_num_i32(self.mex_width)),
            ("mex_height".to_string(), j_num_i32(self.mex_height)),
            ("model_flags".to_string(), j_num_u32(self.model_flags)),
            ("shadow_quality".to_string(), j_num_i32(self.shadow_quality)),
            ("mip_flags".to_string(), j_num_u32(self.mip_flags)),
            (
                "surface_name".to_string(),
                JsonValue::Str(self.surface_name.clone()),
            ),
            ("col_diffuse".to_string(), j_num_u32(self.col_diffuse)),
            (
                "col_reflections".to_string(),
                j_num_u32(self.col_reflections),
            ),
            ("col_specular".to_string(), j_num_u32(self.col_specular)),
            ("col_bump".to_string(), j_num_u32(self.col_bump)),
            (
                "frames".to_string(),
                JsonValue::Array(
                    self.frames
                        .iter()
                        .map(|f| JsonValue::Str(f.clone()))
                        .collect(),
                ),
            ),
        ];

        if !self.surfaces.is_empty() {
            let srfs = self
                .surfaces
                .iter()
                .map(|s| {
                    JsonValue::Object(vec![
                        ("name".to_string(), JsonValue::Str(s.name.clone())),
                        ("shading_type".to_string(), j_num_i32(s.shading_type)),
                        (
                            "translucency_type".to_string(),
                            j_num_i32(s.translucency_type),
                        ),
                        ("rendering_flags".to_string(), j_num_u32(s.rendering_flags)),
                        ("surface_color".to_string(), j_num_u32(s.surface_color)),
                        ("col_diffuse".to_string(), j_num_u32(s.col_diffuse)),
                        ("col_reflections".to_string(), j_num_u32(s.col_reflections)),
                        ("col_specular".to_string(), j_num_u32(s.col_specular)),
                        ("col_bump".to_string(), j_num_u32(s.col_bump)),
                        ("on_color_mask".to_string(), j_num_u32(s.on_color_mask)),
                        ("off_color_mask".to_string(), j_num_u32(s.off_color_mask)),
                    ])
                })
                .collect();
            entries.push(("surfaces".to_string(), JsonValue::Array(srfs)));
        }

        let anims = self
            .animations
            .iter()
            .map(|a| {
                JsonValue::Object(vec![
                    ("name".to_string(), JsonValue::Str(a.name.clone())),
                    (
                        "secs_per_frame".to_string(),
                        JsonValue::Number(a.secs_per_frame as f64),
                    ),
                    (
                        "frames".to_string(),
                        JsonValue::Array(a.frame_indices.iter().map(|&i| j_num_i32(i)).collect()),
                    ),
                ])
            })
            .collect();
        entries.push(("animations".to_string(), JsonValue::Array(anims)));

        let cboxes = self
            .collision_boxes
            .iter()
            .map(|cb| {
                JsonValue::Object(vec![
                    ("name".to_string(), JsonValue::Str(cb.name.clone())),
                    ("min".to_string(), j_vec3(cb.min)),
                    ("max".to_string(), j_vec3(cb.max)),
                ])
            })
            .collect();
        entries.push(("collision_boxes".to_string(), JsonValue::Array(cboxes)));
        entries.push((
            "collide_as_cube".to_string(),
            JsonValue::Bool(self.collide_as_cube),
        ));

        if !self.attachments.is_empty() {
            let atts = self
                .attachments
                .iter()
                .map(|att| {
                    JsonValue::Object(vec![
                        ("center_vertex".to_string(), j_num_i32(att.center_vertex)),
                        ("front_vertex".to_string(), j_num_i32(att.front_vertex)),
                        ("up_vertex".to_string(), j_num_i32(att.up_vertex)),
                        ("position".to_string(), j_vec3(att.position)),
                        ("angles".to_string(), j_vec3(att.angles)),
                    ])
                })
                .collect();
            entries.push(("attachments".to_string(), JsonValue::Array(atts)));
        }

        to_json_pretty(&JsonValue::Object(entries))
    }

    /// Parses a manifest from JSON text, filling optional fields with V010 defaults.
    pub fn from_json(text: &str) -> Result<Self> {
        let root = parse_json(text)?;
        if root.as_object().is_none() {
            return Err(Error::new(0, "manifest root must be a JSON object"));
        }

        let mut m = Self::default();
        if let Some(v) = root.get("version") {
            m.version = json_u32(v, "version")?;
        }
        if let Some(v) = root.get("mex_width") {
            m.mex_width = json_i32(v, "mex_width")?;
        }
        if let Some(v) = root.get("mex_height") {
            m.mex_height = json_i32(v, "mex_height")?;
        }
        if let Some(v) = root.get("model_flags") {
            m.model_flags = json_u32(v, "model_flags")?;
        }
        if let Some(v) = root.get("shadow_quality") {
            m.shadow_quality = json_i32(v, "shadow_quality")?;
        }
        if let Some(v) = root.get("mip_flags") {
            m.mip_flags = json_u32(v, "mip_flags")?;
        }
        if let Some(v) = root.get("surface_name") {
            m.surface_name = v
                .as_str()
                .ok_or_else(|| Error::new(0, "manifest field 'surface_name' must be a string"))?
                .to_string();
        }
        if let Some(v) = root.get("col_diffuse") {
            m.col_diffuse = json_u32(v, "col_diffuse")?;
        }
        if let Some(v) = root.get("col_reflections") {
            m.col_reflections = json_u32(v, "col_reflections")?;
        }
        if let Some(v) = root.get("col_specular") {
            m.col_specular = json_u32(v, "col_specular")?;
        }
        if let Some(v) = root.get("col_bump") {
            m.col_bump = json_u32(v, "col_bump")?;
        }
        if let Some(v) = root.get("collide_as_cube") {
            m.collide_as_cube = v
                .as_bool()
                .ok_or_else(|| Error::new(0, "manifest field 'collide_as_cube' must be a bool"))?;
        }

        let frames_val = root
            .get("frames")
            .ok_or_else(|| Error::new(0, "manifest missing required 'frames' array"))?;
        let frames_arr = frames_val
            .as_array()
            .ok_or_else(|| Error::new(0, "manifest field 'frames' must be an array"))?;
        for item in frames_arr {
            let path = item
                .as_str()
                .ok_or_else(|| Error::new(0, "each entry in 'frames' must be a string path"))?;
            m.frames.push(path.to_string());
        }

        if let Some(v) = root.get("surfaces") {
            let arr = v
                .as_array()
                .ok_or_else(|| Error::new(0, "manifest field 'surfaces' must be an array"))?;
            for item in arr {
                let mut s = SurfaceSpec::default();
                if let Some(x) = item.get("name") {
                    s.name = x
                        .as_str()
                        .ok_or_else(|| Error::new(0, "surface 'name' must be a string"))?
                        .to_string();
                }
                if let Some(x) = item.get("shading_type") {
                    s.shading_type = json_i32(x, "surface.shading_type")?;
                }
                if let Some(x) = item.get("translucency_type") {
                    s.translucency_type = json_i32(x, "surface.translucency_type")?;
                }
                if let Some(x) = item.get("rendering_flags") {
                    s.rendering_flags = json_u32(x, "surface.rendering_flags")?;
                }
                if let Some(x) = item.get("surface_color") {
                    s.surface_color = json_u32(x, "surface.surface_color")?;
                }
                if let Some(x) = item.get("col_diffuse") {
                    s.col_diffuse = json_u32(x, "surface.col_diffuse")?;
                }
                if let Some(x) = item.get("col_reflections") {
                    s.col_reflections = json_u32(x, "surface.col_reflections")?;
                }
                if let Some(x) = item.get("col_specular") {
                    s.col_specular = json_u32(x, "surface.col_specular")?;
                }
                if let Some(x) = item.get("col_bump") {
                    s.col_bump = json_u32(x, "surface.col_bump")?;
                }
                if let Some(x) = item.get("on_color_mask") {
                    s.on_color_mask = json_u32(x, "surface.on_color_mask")?;
                }
                if let Some(x) = item.get("off_color_mask") {
                    s.off_color_mask = json_u32(x, "surface.off_color_mask")?;
                }
                m.surfaces.push(s);
            }
        }

        if let Some(v) = root.get("animations") {
            let arr = v
                .as_array()
                .ok_or_else(|| Error::new(0, "manifest field 'animations' must be an array"))?;
            for item in arr {
                let name = item
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .ok_or_else(|| Error::new(0, "animation missing string 'name'"))?
                    .to_string();
                let secs_per_frame = match item.get("secs_per_frame") {
                    Some(x) => json_f32(x, "animation.secs_per_frame")?,
                    None => 0.1,
                };
                let f_arr = item
                    .get("frames")
                    .and_then(JsonValue::as_array)
                    .ok_or_else(|| Error::new(0, "animation missing 'frames' array"))?;
                let mut frame_indices = Vec::with_capacity(f_arr.len());
                for fi in f_arr {
                    frame_indices.push(json_i32(fi, "animation.frames[]")?);
                }
                m.animations.push(AnimSequence {
                    name,
                    secs_per_frame,
                    frame_indices,
                });
            }
        }

        if let Some(v) = root.get("collision_boxes") {
            let arr = v.as_array().ok_or_else(|| {
                Error::new(0, "manifest field 'collision_boxes' must be an array")
            })?;
            for item in arr {
                let name = item
                    .get("name")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Default")
                    .to_string();
                let min = json_vec3(
                    item.get("min")
                        .ok_or_else(|| Error::new(0, "collision_box missing 'min'"))?,
                    "collision_box.min",
                )?;
                let max = json_vec3(
                    item.get("max")
                        .ok_or_else(|| Error::new(0, "collision_box missing 'max'"))?,
                    "collision_box.max",
                )?;
                m.collision_boxes.push(CollisionBox { min, max, name });
            }
        }

        if let Some(v) = root.get("attachments") {
            let arr = v
                .as_array()
                .ok_or_else(|| Error::new(0, "manifest field 'attachments' must be an array"))?;
            for item in arr {
                let center_vertex = json_i32(
                    item.get("center_vertex")
                        .ok_or_else(|| Error::new(0, "attachment missing 'center_vertex'"))?,
                    "attachment.center_vertex",
                )?;
                let front_vertex = json_i32(
                    item.get("front_vertex")
                        .ok_or_else(|| Error::new(0, "attachment missing 'front_vertex'"))?,
                    "attachment.front_vertex",
                )?;
                let up_vertex = json_i32(
                    item.get("up_vertex")
                        .ok_or_else(|| Error::new(0, "attachment missing 'up_vertex'"))?,
                    "attachment.up_vertex",
                )?;
                let position = match item.get("position") {
                    Some(x) => json_vec3(x, "attachment.position")?,
                    None => [0.0; 3],
                };
                let angles = match item.get("angles") {
                    Some(x) => json_vec3(x, "attachment.angles")?,
                    None => [0.0; 3],
                };
                m.attachments.push(Attachment {
                    center_vertex,
                    front_vertex,
                    up_vertex,
                    position,
                    angles,
                });
            }
        }

        Ok(m)
    }
}

struct ResolvedSurfaces {
    specs: Vec<SurfaceSpec>,
    poly_surface_idx: Vec<i32>,
    poly_lists: Vec<Vec<i32>>,
    tvx_lists: Vec<Vec<i32>>,
}

fn resolve_surfaces(input: &AnimatedMdlInput, poly_verts: &[[(i32, i32); 3]]) -> ResolvedSurfaces {
    let mut specs: Vec<SurfaceSpec> = input.surfaces.clone();
    let mut name_to_idx: HashMap<String, usize> = HashMap::new();
    for (idx, s) in specs.iter().enumerate() {
        name_to_idx.entry(s.name.clone()).or_insert(idx);
    }

    let mut poly_surface_idx = Vec::with_capacity(poly_verts.len());
    for tri_i in 0..poly_verts.len() {
        let mat_name = input
            .base_mesh
            .triangle_materials
            .get(tri_i)
            .and_then(|o| o.as_deref());
        let srf_idx = match mat_name {
            Some(name) => {
                if let Some(&idx) = name_to_idx.get(name) {
                    idx
                } else {
                    let idx = specs.len();
                    specs.push(SurfaceSpec::with_name(name));
                    name_to_idx.insert(name.to_string(), idx);
                    idx
                }
            }
            None => {
                if specs.is_empty() {
                    let s = SurfaceSpec::with_name(&input.surface_name);
                    name_to_idx.insert(s.name.clone(), 0);
                    specs.push(s);
                }
                0
            }
        };
        poly_surface_idx.push(srf_idx as i32);
    }

    if specs.is_empty() {
        specs.push(SurfaceSpec::with_name(&input.surface_name));
    }

    let mut poly_lists: Vec<Vec<i32>> = vec![Vec::new(); specs.len()];
    let mut tvx_sets: Vec<BTreeSet<i32>> = vec![BTreeSet::new(); specs.len()];
    for (poly_i, (&srf_idx, tri)) in poly_surface_idx.iter().zip(poly_verts.iter()).enumerate() {
        let si = srf_idx as usize;
        poly_lists[si].push(poly_i as i32);
        for &(_, tv) in tri {
            tvx_sets[si].insert(tv);
        }
    }
    let tvx_lists: Vec<Vec<i32>> = tvx_sets
        .into_iter()
        .map(|s| s.into_iter().collect())
        .collect();
    ResolvedSurfaces {
        specs,
        poly_surface_idx,
        poly_lists,
        tvx_lists,
    }
}

/// Encodes an [`AnimatedMdlInput`] into a multi-frame (or single-frame) `.mdl` V010 binary stream.
///
/// Preserves the exact 3D vertex ordering of `input.base_mesh.positions` so attachment
/// vertex indices (`center_vertex`, `front_vertex`, `up_vertex`) remain invariant.
pub fn encode_animated_v10(input: &AnimatedMdlInput) -> Result<Vec<u8>> {
    if input.mex_width <= 0 || input.mex_height <= 0 {
        return Err(Error::new(
            0,
            format!(
                "mex dimensions must be positive, got {}x{}",
                input.mex_width, input.mex_height
            ),
        ));
    }
    let vertex_count = input.base_mesh.positions.len();
    if vertex_count == 0 {
        return Err(Error::new(0, "cannot encode model with 0 vertices"));
    }
    if input.base_mesh.triangles.is_empty() {
        return Err(Error::new(0, "cannot encode model with 0 triangles"));
    }
    let frame_count = input.frames.len();
    if frame_count == 0 {
        return Err(Error::new(0, "cannot encode model with 0 frames"));
    }

    // Validate frames and compute per-frame and global AABBs.
    let mut frame_bboxes: Vec<([f32; 3], [f32; 3])> = Vec::with_capacity(frame_count);
    let mut global_min = [f32::INFINITY; 3];
    let mut global_max = [f32::NEG_INFINITY; 3];
    for (fi, frame) in input.frames.iter().enumerate() {
        if frame.len() != vertex_count {
            return Err(Error::new(
                0,
                format!(
                    "frame {fi} vertex count mismatch: expected {vertex_count}, got {}",
                    frame.len()
                ),
            ));
        }
        let mut bmin = frame[0];
        let mut bmax = frame[0];
        for (vi, p) in frame.iter().enumerate() {
            for a in 0..3 {
                if !p[a].is_finite() {
                    return Err(Error::new(
                        0,
                        format!("non-finite vertex position at frame {fi} vertex {vi}"),
                    ));
                }
                bmin[a] = bmin[a].min(p[a]);
                bmax[a] = bmax[a].max(p[a]);
            }
        }
        for a in 0..3 {
            global_min[a] = global_min[a].min(bmin[a]);
            global_max[a] = global_max[a].max(bmax[a]);
        }
        frame_bboxes.push((bmin, bmax));
    }

    // Validate attachments against vertex_count.
    for (ai, att) in input.attachments.iter().enumerate() {
        for (role, idx) in [
            ("center_vertex", att.center_vertex),
            ("front_vertex", att.front_vertex),
            ("up_vertex", att.up_vertex),
        ] {
            if idx < 0 || idx as usize >= vertex_count {
                return Err(Error::new(
                    0,
                    format!(
                        "attachment {ai} {role} {idx} out of range (vertex_count = {vertex_count})"
                    ),
                ));
            }
        }
    }

    // Validate animations if provided.
    for (ai, seq) in input.animations.iter().enumerate() {
        if !seq.secs_per_frame.is_finite() || seq.secs_per_frame <= 0.0 {
            return Err(Error::new(
                0,
                format!(
                    "animation {ai} ('{}') has invalid secs_per_frame {}",
                    seq.name, seq.secs_per_frame
                ),
            ));
        }
        if seq.frame_indices.is_empty() {
            return Err(Error::new(
                0,
                format!("animation {ai} ('{}') has no frame indices", seq.name),
            ));
        }
        for &fidx in &seq.frame_indices {
            if fidx < 0 || fidx as usize >= frame_count {
                return Err(Error::new(
                    0,
                    format!(
                        "animation {ai} ('{}') references out-of-range frame {fidx} (frame_count = {frame_count})",
                        seq.name
                    ),
                ));
            }
        }
    }

    // Global center and stretch across all frames.
    let mut center = [0.0f32; 3];
    let mut stretch = [1.0f32; 3];
    for a in 0..3 {
        center[a] = (global_min[a] + global_max[a]) * 0.5;
        let half = (global_max[a] - global_min[a]) * 0.5;
        stretch[a] = if half > 0.0 { half / 32767.0 } else { 1.0 };
    }

    // Deduplicate (pos_idx, uv_idx) corners into TXV2 records while preserving 3D vertex order.
    let mut tvx_map: HashMap<(usize, usize), i32> = HashMap::new();
    let mut tvx_records: Vec<(usize, [f32; 2])> = Vec::new();
    let mut poly_verts: Vec<[(i32, i32); 3]> = Vec::with_capacity(input.base_mesh.triangles.len());
    for tri in &input.base_mesh.triangles {
        let mut out_tri = [(0i32, 0i32); 3];
        for (k, &(vi, uvi)) in tri.iter().enumerate() {
            if vi >= vertex_count {
                return Err(Error::new(
                    0,
                    format!("triangle references out-of-range vertex {vi}"),
                ));
            }
            if uvi >= input.base_mesh.uvs.len() {
                return Err(Error::new(
                    0,
                    format!("triangle references out-of-range UV {uvi}"),
                ));
            }
            let tv_idx = *tvx_map.entry((vi, uvi)).or_insert_with(|| {
                let idx = tvx_records.len() as i32;
                tvx_records.push((vi, input.base_mesh.uvs[uvi]));
                idx
            });
            out_tri[k] = (vi as i32, tv_idx);
        }
        poly_verts.push(out_tri);
    }

    let ResolvedSurfaces {
        specs: surfaces,
        poly_surface_idx,
        poly_lists,
        tvx_lists,
    } = resolve_surfaces(input, &poly_verts);

    let tri_count = poly_verts.len();
    let tvx_count = tvx_records.len();
    let total_verts = frame_count * vertex_count;

    let mut w = Writer::with_capacity(
        2048 + total_verts * 8
            + frame_count * 24
            + vertex_count * 16
            + tri_count * 40
            + tvx_count * 52,
    );

    // 3.1 Header and Early Flags
    w.write_tag(*b"MDAT");
    w.write_tag(*b"V010");
    w.write_u32(input.model_flags | MDL_FLAG_16BIT_VERTICES);
    w.write_sized_chunk_i32(*b"IVTX", vertex_count as i32);
    w.write_sized_chunk_i32(*b"IFRM", frame_count as i32);

    // 3.2 Frame Vertex Array (AV17, frame-major, 8 bytes per vertex)
    w.write_tag(*b"AV17");
    w.write_u32((total_verts * 8) as u32);
    for frame in &input.frames {
        let normals = compute_vertex_normals_from(frame, &input.base_mesh.triangles);
        for (p, n) in frame.iter().zip(normals.iter()) {
            let qx = ((p[0] - center[0]) / stretch[0])
                .round()
                .clamp(-32767.0, 32767.0) as i16;
            let qy = ((p[1] - center[1]) / stretch[1])
                .round()
                .clamp(-32767.0, 32767.0) as i16;
            let qz = ((p[2] - center[2]) / stretch[2])
                .round()
                .clamp(-32767.0, 32767.0) as i16;
            let (norm_h, norm_p) = encode_av17_normal(*n);
            w.write_i16(qx);
            w.write_i16(qy);
            w.write_i16(qz);
            w.write_u8(norm_h);
            w.write_u8(norm_p);
        }
    }

    // 3.3 Frame Info (AFIN), Reference Pose (AMMV = frame 0), Mip Masks (AVMK), Mip Header
    w.write_tag(*b"AFIN");
    w.write_i32((frame_count * 24) as i32);
    for &(bmin, bmax) in &frame_bboxes {
        w.write_vec3_f32(bmin);
        w.write_vec3_f32(bmax);
    }

    w.write_tag(*b"AMMV");
    w.write_i32((vertex_count * 12) as i32);
    for &p in &input.frames[0] {
        w.write_vec3_f32(p);
    }

    w.write_tag(*b"AVMK");
    w.write_i32((vertex_count * 4) as i32);
    for _ in 0..vertex_count {
        w.write_u32(1);
    }

    w.write_sized_chunk_i32(*b"IMIP", 1);

    w.write_tag(*b"FMIP");
    w.write_i32(128);
    for _ in 0..32 {
        w.write_f32(8.0);
    }

    // 3.4 Mip 0 Polygons (MDP2)
    w.write_sized_chunk_i32(*b"IPOL", tri_count as i32);
    for (tri, &srf_idx) in poly_verts.iter().zip(poly_surface_idx.iter()) {
        w.write_tag(*b"MDP2");
        w.write_i32(3);
        for &(mv, tv) in tri {
            w.write_i32(mv);
            w.write_i32(tv);
        }
        w.write_u32(0); // render_flags
        w.write_u32(0xFFFF_FFFF); // color_alpha
        w.write_i32(srf_idx);
    }

    // 5.2 TXV2 Texture Vertices (52 bytes each)
    let mw = input.mex_width as f32;
    let mh = input.mex_height as f32;
    w.write_i32(tvx_count as i32);
    w.write_tag(*b"TXV2");
    w.write_u32((tvx_count * 52) as u32);
    for &(mv, [u, v]) in &tvx_records {
        w.write_vec3_f32([u, v, 0.0]);
        let u_mex = (u * mw).round() as i32;
        let v_mex = (v * mh).round() as i32;
        w.write_mex2([u_mex, v_mex]);
        w.write_i32(0); // done_or_srf_vx
        w.write_i32(mv as i32);
        w.write_vec3_f32([1.0, 0.0, 0.0]); // tangent_u
        w.write_vec3_f32([0.0, 1.0, 0.0]); // tangent_v
    }

    // 5.3 Mapping Surfaces (V010)
    w.write_i32(surfaces.len() as i32);
    for (si, s) in surfaces.iter().enumerate() {
        w.write_string(&s.name);
        w.write_vec3_f32([0.0, 0.0, 0.0]); // offset_2d
        w.write_vec3_f32([0.0, 0.0, 0.0]); // hpb
        w.write_f32(1.0); // zoom
        w.write_i32(s.shading_type);
        w.write_i32(s.translucency_type);
        w.write_u32(s.rendering_flags);
        w.write_i32(poly_lists[si].len() as i32);
        for &pi in &poly_lists[si] {
            w.write_i32(pi);
        }
        w.write_i32(tvx_lists[si].len() as i32);
        for &ti in &tvx_lists[si] {
            w.write_i32(ti);
        }
        w.write_u32(s.surface_color);
        w.write_u32(s.col_diffuse);
        w.write_u32(s.col_reflections);
        w.write_u32(s.col_specular);
        w.write_u32(s.col_bump);
        w.write_u32(s.on_color_mask);
        w.write_u32(s.off_color_mask);
    }

    // 5.4 Mip Flags and Per-Patch Polygons
    w.write_u32(input.mip_flags);
    w.write_i32(0); // patch_count

    // 3.5 Texture Patches (PTC2, 32 empty slots)
    w.write_tag(*b"PTC2");
    for _ in 0..32 {
        w.write_string("");
        w.write_dfnm("");
        w.write_mex2([0, 0]);
        w.write_f32(1.0);
    }

    // 3.6 Mapping Dimensions, Shadow Quality, Stretch, Center
    w.write_sized_chunk_i32(*b"STXW", input.mex_width);
    w.write_sized_chunk_i32(*b"STXH", input.mex_height);
    w.write_i32(input.shadow_quality);
    w.write_vec3_f32(stretch);
    w.write_vec3_f32(center);

    // 3.7 Collision Boxes + COLI flag
    if input.collision_boxes.is_empty() {
        w.write_i32(1);
        w.write_vec3_f32(global_min);
        w.write_vec3_f32(global_max);
        w.write_string("Default");
    } else {
        w.write_i32(input.collision_boxes.len() as i32);
        for cb in &input.collision_boxes {
            w.write_vec3_f32(cb.min);
            w.write_vec3_f32(cb.max);
            w.write_string(&cb.name);
        }
    }
    w.write_tag(*b"COLI");
    w.write_i32(if input.collide_as_cube { 1 } else { 0 });

    // 3.8 Attachments
    w.write_i32(input.attachments.len() as i32);
    for att in &input.attachments {
        w.write_i32(att.center_vertex);
        w.write_i32(att.front_vertex);
        w.write_i32(att.up_vertex);
        w.write_vec3_f32(att.position);
        w.write_vec3_f32(att.angles);
    }

    // 3.9 Color Names
    w.write_sized_chunk_i32(*b"ICLN", 0);

    // 3.10 Animation Data (ADAT, no outer ANIM tag)
    let anim = if input.animations.is_empty() {
        AnimData {
            animations: vec![AnimSequence {
                name: "DEFAULT".to_string(),
                secs_per_frame: 0.1,
                frame_indices: (0..frame_count as i32).collect(),
            }],
        }
    } else {
        AnimData {
            animations: input.animations.clone(),
        }
    };
    write_anim_data(&mut w, &anim);

    // 3.11 Trailing Global Material Colors (V010)
    w.write_u32(input.col_diffuse);
    w.write_u32(input.col_reflections);
    w.write_u32(input.col_specular);
    w.write_u32(input.col_bump);

    Ok(w.into_inner())
}

/// Exports an [`MdlFile`] at `mip_index` to `<output_dir>/manifest.json` and
/// `<output_dir>/frames/frame_0000.obj` .. `frame_NNNN.obj`, preserving exact 3D vertex order,
/// surfaces, animations, collision boxes, and attachments.
pub fn export_mdl_to_anim_dir(
    mdl: &MdlFile,
    mip_index: usize,
    output_dir: &Path,
) -> Result<MdlManifest> {
    let mip = mdl.mips.get(mip_index).ok_or_else(|| {
        Error::new(
            0,
            format!(
                "mip_index {mip_index} out of range (mip_count = {})",
                mdl.mips.len()
            ),
        )
    })?;
    if mdl.frame_count <= 0 {
        return Err(Error::new(0, "cannot export model with 0 frames"));
    }

    let frames_dir = output_dir.join("frames");
    fs::create_dir_all(&frames_dir)
        .map_err(|e| Error::new(0, format!("create dir {}: {e}", frames_dir.display())))?;

    let mut frame_paths = Vec::with_capacity(mdl.frame_count as usize);
    for f in 0..mdl.frame_count as usize {
        let rel = format!("frames/frame_{f:04}.obj");
        let obj = mdl.to_obj(mip_index, f)?;
        let full = output_dir.join(&rel);
        fs::write(&full, obj)
            .map_err(|e| Error::new(0, format!("write {}: {e}", full.display())))?;
        frame_paths.push(rel);
    }

    let surfaces: Vec<SurfaceSpec> = mip
        .surfaces
        .iter()
        .map(|s| SurfaceSpec {
            name: s.name.clone(),
            shading_type: s.shading_type,
            translucency_type: s.translucency_type,
            rendering_flags: s.rendering_flags,
            surface_color: s.surface_color,
            col_diffuse: s.col_diffuse.unwrap_or(0xFFFF_FFFF),
            col_reflections: s.col_reflections.unwrap_or(0xFFFF_FFFF),
            col_specular: s.col_specular.unwrap_or(0xFFFF_FFFF),
            col_bump: s.col_bump.unwrap_or(0xFFFF_FFFF),
            on_color_mask: s.on_color_mask.unwrap_or(0x4000_0000),
            off_color_mask: s.off_color_mask.unwrap_or(0x8000_0000),
        })
        .collect();

    let manifest = MdlManifest {
        version: 1,
        mex_width: if mdl.mex_width > 0 {
            mdl.mex_width
        } else {
            256
        },
        mex_height: if mdl.mex_height > 0 {
            mdl.mex_height
        } else {
            256
        },
        model_flags: mdl.model_flags,
        shadow_quality: mdl.shadow_quality,
        mip_flags: mip.mip_flags,
        surface_name: surfaces
            .first()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Default".to_string()),
        frames: frame_paths,
        animations: mdl.anim.animations.clone(),
        collision_boxes: mdl.collision_boxes.clone(),
        collide_as_cube: mdl.collide_as_cube,
        attachments: mdl.attachments.clone(),
        surfaces,
        col_diffuse: mdl.col_diffuse.unwrap_or(0xFFFF_FFFF),
        col_reflections: mdl.col_reflections.unwrap_or(0xFFFF_FFFF),
        col_specular: mdl.col_specular.unwrap_or(0xFFFF_FFFF),
        col_bump: mdl.col_bump.unwrap_or(0xFFFF_FFFF),
    };

    let manifest_path = output_dir.join("manifest.json");
    fs::write(&manifest_path, manifest.to_json())
        .map_err(|e| Error::new(0, format!("write {}: {e}", manifest_path.display())))?;

    Ok(manifest)
}

/// Loads a manifest and its per-frame OBJ files into an [`AnimatedMdlInput`].
pub fn load_animated_input_from_manifest(manifest_path: &Path) -> Result<AnimatedMdlInput> {
    let text = fs::read_to_string(manifest_path)
        .map_err(|e| Error::new(0, format!("read {}: {e}", manifest_path.display())))?;
    let manifest = MdlManifest::from_json(&text)?;
    if manifest.frames.is_empty() {
        return Err(Error::new(0, "manifest 'frames' array cannot be empty"));
    }

    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let f0_path = base_dir.join(&manifest.frames[0]);
    let f0_text = fs::read_to_string(&f0_path)
        .map_err(|e| Error::new(0, format!("read frame 0 {}: {e}", f0_path.display())))?;
    let base_mesh = parse_obj(&f0_text)?;

    let mut frames = Vec::with_capacity(manifest.frames.len());
    frames.push(base_mesh.positions.clone());
    for (i, rel) in manifest.frames.iter().enumerate().skip(1) {
        let fp = base_dir.join(rel);
        let ft = fs::read_to_string(&fp)
            .map_err(|e| Error::new(0, format!("read frame {i} {}: {e}", fp.display())))?;
        let pos = parse_obj_positions(&ft)?;
        frames.push(pos);
    }

    Ok(AnimatedMdlInput {
        mex_width: manifest.mex_width,
        mex_height: manifest.mex_height,
        model_flags: manifest.model_flags,
        shadow_quality: manifest.shadow_quality,
        mip_flags: manifest.mip_flags,
        surface_name: manifest.surface_name,
        base_mesh,
        frames,
        animations: manifest.animations,
        collision_boxes: manifest.collision_boxes,
        collide_as_cube: manifest.collide_as_cube,
        attachments: manifest.attachments,
        surfaces: manifest.surfaces,
        col_diffuse: manifest.col_diffuse,
        col_reflections: manifest.col_reflections,
        col_specular: manifest.col_specular,
        col_bump: manifest.col_bump,
    })
}

/// Loads a manifest bundle from `manifest_path` and encodes it as a V010 `.mdl` binary stream.
pub fn encode_manifest_to_v10(
    manifest_path: &Path,
    mex_override: Option<(i32, i32)>,
) -> Result<Vec<u8>> {
    let mut input = load_animated_input_from_manifest(manifest_path)?;
    if let Some((w, h)) = mex_override {
        input.mex_width = w;
        input.mex_height = h;
    }
    encode_animated_v10(&input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mdl::{FrameVertexFormat, MdlVersion};

    fn sample_input() -> AnimatedMdlInput {
        let obj = "\
v -1.0 0.0 -1.0
v  1.0 0.0 -1.0
v  1.0 0.0  1.0
v -1.0 0.0  1.0
v  0.0 2.0  0.0
vt 0.0 0.0
vt 1.0 0.0
vt 1.0 1.0
vt 0.0 1.0
vt 0.5 1.0
usemtl Body
f 1/1 2/2 3/3 4/4
usemtl \\\\Moebius\\Spine 1
f 1/1 5/5 2/2
f 2/2 5/5 3/3
";
        let base_mesh = parse_obj(obj).unwrap();
        let f0 = base_mesh.positions.clone();
        let f1 = f0.iter().map(|p| [p[0], p[1] + 0.5, p[2] * 1.2]).collect();
        let f2 = f0.iter().map(|p| [p[0] * 1.5, p[1] - 0.25, p[2]]).collect();

        AnimatedMdlInput {
            mex_width: 512,
            mex_height: 512,
            model_flags: MDL_FLAG_16BIT_VERTICES,
            shadow_quality: 100,
            mip_flags: 0x3,
            surface_name: "Body".to_string(),
            base_mesh,
            frames: vec![f0, f1, f2],
            animations: vec![
                AnimSequence {
                    name: "DEFAULT".to_string(),
                    secs_per_frame: 0.1,
                    frame_indices: vec![0],
                },
                AnimSequence {
                    name: "WALK".to_string(),
                    secs_per_frame: 0.05,
                    frame_indices: vec![0, 1, 2, 1],
                },
            ],
            collision_boxes: vec![
                CollisionBox {
                    name: "STAND".to_string(),
                    min: [-1.0, 0.0, -1.0],
                    max: [1.0, 2.0, 1.0],
                },
                CollisionBox {
                    name: "CROUCH".to_string(),
                    min: [-1.0, 0.0, -1.0],
                    max: [1.0, 1.2, 1.0],
                },
            ],
            collide_as_cube: true,
            attachments: vec![Attachment {
                center_vertex: 4,
                front_vertex: 2,
                up_vertex: 0,
                position: [0.1, 0.2, 0.3],
                angles: [10.0, 20.0, 30.0],
            }],
            surfaces: vec![
                SurfaceSpec::with_name("Body"),
                SurfaceSpec {
                    name: "\\\\Moebius\\Spine 1".to_string(),
                    shading_type: 1,
                    translucency_type: 1,
                    rendering_flags: 0x20A1,
                    ..SurfaceSpec::default()
                },
            ],
            col_diffuse: 0xFFFF_FFFF,
            col_reflections: 0xFFFF_FF00,
            col_specular: 0xFFFF_FF00,
            col_bump: 0xFFFF_FF00,
        }
    }

    #[test]
    fn test_animated_v10_synthetic_round_trip() {
        let input = sample_input();
        let encoded = encode_animated_v10(&input).unwrap();
        let mdl = MdlFile::parse(&encoded).unwrap();

        assert_eq!(mdl.version, MdlVersion::V010);
        assert_eq!(mdl.vertex_format, FrameVertexFormat::Av17);
        assert_eq!(mdl.bytes_consumed, encoded.len());
        assert_eq!(mdl.vertex_count, 5);
        assert_eq!(mdl.frame_count, 3);
        assert_eq!(mdl.shadow_quality, 100);
        assert_eq!(mdl.mips[0].mip_flags, 0x3);
        assert_eq!(mdl.collision_boxes.len(), 2);
        assert_eq!(mdl.collision_boxes[0].name, "STAND");
        assert_eq!(mdl.collision_boxes[1].name, "CROUCH");
        assert!(mdl.collide_as_cube);
        assert_eq!(mdl.attachments, input.attachments);
        assert_eq!(mdl.anim.animations, input.animations);
        assert_eq!(mdl.mips[0].surfaces.len(), 2);
        assert_eq!(mdl.mips[0].surfaces[0].name, "Body");
        assert_eq!(mdl.mips[0].surfaces[1].name, "\\\\Moebius\\Spine 1");
        assert_eq!(mdl.mips[0].surfaces[1].translucency_type, 1);
        assert_eq!(mdl.mips[0].surfaces[1].rendering_flags, 0x20A1);
        assert_eq!(mdl.mips[0].surfaces[0].on_color_mask, Some(0x4000_0000));
        assert_eq!(mdl.mips[0].surfaces[0].off_color_mask, Some(0x8000_0000));
        assert_eq!(mdl.col_reflections, Some(0xFFFF_FF00));

        // Verify per-frame vertex positions stay within quantization tolerance.
        for (fi, orig_frame) in input.frames.iter().enumerate() {
            let dec = mdl.frame_positions(fi).unwrap();
            for (op, dp) in orig_frame.iter().zip(dec.iter()) {
                for a in 0..3 {
                    let tol = 0.5 * mdl.stretch[a] + 1e-5;
                    assert!((op[a] - dp[a]).abs() <= tol);
                }
            }
        }
    }

    #[test]
    fn test_manifest_json_defaults_and_round_trip() {
        let minimal = r#"{"frames": ["f0.obj", "f1.obj"]}"#;
        let m = MdlManifest::from_json(minimal).unwrap();
        assert_eq!(m.frames, vec!["f0.obj", "f1.obj"]);
        assert_eq!(m.mip_flags, 0x3);
        assert_eq!(m.mex_width, 256);
        assert_eq!(m.mex_height, 256);
        assert!(!m.collide_as_cube);

        let full = MdlManifest {
            frames: vec!["frames/frame_0000.obj".to_string()],
            surfaces: vec![SurfaceSpec::with_name("\\\\Moebius\\Isi4")],
            attachments: vec![Attachment {
                center_vertex: 0,
                front_vertex: 1,
                up_vertex: 2,
                position: [0.0, 1.0, -2.0],
                angles: [0.0, 90.0, 0.0],
            }],
            ..MdlManifest::default()
        };
        let parsed = MdlManifest::from_json(&full.to_json()).unwrap();
        assert_eq!(parsed, full);
    }

    #[test]
    fn test_animated_validation_errors() {
        let mut bad = sample_input();
        bad.frames[1].pop();
        assert!(encode_animated_v10(&bad).is_err());

        let mut bad = sample_input();
        bad.animations[0].frame_indices = vec![99];
        assert!(encode_animated_v10(&bad).is_err());

        let mut bad = sample_input();
        bad.animations[0].secs_per_frame = 0.0;
        assert!(encode_animated_v10(&bad).is_err());

        let mut bad = sample_input();
        bad.attachments[0].up_vertex = 50;
        assert!(encode_animated_v10(&bad).is_err());
    }

    #[test]
    fn test_export_and_reencode_bundle_dir() {
        let input = sample_input();
        let bytes = encode_animated_v10(&input).unwrap();
        let mdl = MdlFile::parse(&bytes).unwrap();

        let dir = std::env::temp_dir().join(format!(
            "se1_anim_bundle_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _manifest = export_mdl_to_anim_dir(&mdl, 0, &dir).unwrap();
        let reencoded = encode_manifest_to_v10(&dir.join("manifest.json"), None).unwrap();
        let _ = fs::remove_dir_all(&dir);

        let redec = MdlFile::parse(&reencoded).unwrap();
        assert_eq!(redec.vertex_count, mdl.vertex_count);
        assert_eq!(redec.frame_count, mdl.frame_count);
        assert_eq!(redec.anim.animations, mdl.anim.animations);
        assert_eq!(redec.collision_boxes, mdl.collision_boxes);
        assert_eq!(redec.collide_as_cube, mdl.collide_as_cube);
        assert_eq!(redec.attachments, mdl.attachments);
        assert_eq!(redec.mips[0].surfaces.len(), mdl.mips[0].surfaces.len());
    }
}
