use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::{format_tag, AaBBox3f, Placement3D, Plane3d, Plane3f, Reader, Result};

pub use crate::wld_encode::encode_wld;
pub use crate::wld_json::{
    apply_wld_json_patch, export_wld_to_json, patch_wld_bytes_from_json, WldPatchSummary,
};

// Sector flags (Section 5.3.1)
pub const BSCF_SELECTED: u32 = 0x0000_0001;
pub const BSCF_HIDDEN: u32 = 0x0000_0002;
pub const BSCF_SELECTEDFORCSG: u32 = 0x0000_0004;
pub const BSCF_OPENSECTOR: u32 = 0x0000_0008;
pub const BSCF_INVISIBLE: u32 = 0x0000_0020;

// Polygon flags (Section 5.4.1)
pub const BPOF_DOUBLESIDED: u32 = 0x0000_0008;
pub const BPOF_SHOOTTHRU: u32 = 0x0000_0010;
pub const BPOF_TRANSPARENT: u32 = 0x0000_0020;
pub const BPOF_PASSABLE: u32 = 0x0000_0800;
pub const BPOF_FULLBRIGHT: u32 = 0x0000_4000;
pub const BPOF_TRANSLUCENT: u32 = 0x0000_8000;
pub const BPOF_INVISIBLE: u32 = 0x0002_0000;
pub const BPOF_PORTAL: u32 = 0x0040_0000;
pub const BPOF_INVALIDTRIANGLES: u32 = 0x2000_0000;
pub const BPOF_OCCLUDER: u32 = 0x4000_0000;

// Entity render types (Section 7.2.1)
pub const RT_ILLEGAL: u32 = 1;
pub const RT_NONE: u32 = 2;
pub const RT_MODEL: u32 = 3;
pub const RT_BRUSH: u32 = 4;
pub const RT_EDITORMODEL: u32 = 5;
pub const RT_VOID: u32 = 7;
pub const RT_FIELDBRUSH: u32 = 8;
pub const RT_SKAMODEL: u32 = 9;
pub const RT_SKAEDITORMODEL: u32 = 10;
pub const RT_TERRAIN: u32 = 11;

// Entity flags (Section 7.2.2)
pub const ENF_ZONING: u32 = 0x0000_0002;
pub const ENF_DELETED: u32 = 0x0000_0004;
pub const ENF_ALIVE: u32 = 0x0000_0008;
pub const ENF_BACKGROUND: u32 = 0x0000_0200;
pub const ENF_INVISIBLE: u32 = 0x0000_1000;
pub const ENF_HIDDEN: u32 = 0x0020_0000;

// Property type tags (Section 7.3.1)
pub const EPT_ENUM: u8 = 1;
pub const EPT_BOOL: u8 = 2;
pub const EPT_FLOAT: u8 = 3;
pub const EPT_COLOR: u8 = 4;
pub const EPT_STRING: u8 = 5;
pub const EPT_RANGE: u8 = 6;
pub const EPT_ENTITYPTR: u8 = 7;
pub const EPT_FILENAME: u8 = 8;
pub const EPT_INDEX: u8 = 9;
pub const EPT_ANIMATION: u8 = 10;
pub const EPT_ILLUMINATIONTYPE: u8 = 11;
pub const EPT_FLOATAABBOX3D: u8 = 12;
pub const EPT_ANGLE: u8 = 13;
pub const EPT_FLOAT3D: u8 = 14;
pub const EPT_ANGLE3D: u8 = 15;
pub const EPT_FLOATPLANE3D: u8 = 16;
pub const EPT_MODELOBJECT: u8 = 17;
pub const EPT_PLACEMENT3D: u8 = 18;
pub const EPT_ANIMOBJECT: u8 = 19;
pub const EPT_FILENAMENODEP: u8 = 20;
pub const EPT_SOUNDOBJECT: u8 = 21;
pub const EPT_STRINGTRANS: u8 = 22;
pub const EPT_FLOATQUAT3D: u8 = 23;
pub const EPT_FLOATMATRIX3D: u8 = 24;
pub const EPT_FLAGS: u8 = 25;
pub const EPT_MODELINSTANCE: u8 = 26;

#[derive(Debug, Clone, PartialEq)]
pub struct WldFile {
    pub build_major: Option<i32>,
    pub brush_world_info: Option<WorldInfo>,
    pub has_brush_dict: bool,
    pub brush_dict_entries: Vec<String>,
    /// Verbatim brush payload bytes (`BRAR ... EOAR` plus optional `TRAR ... EOTA`).
    pub raw_brush_payload: Vec<u8>,
    pub brushes: Vec<Brush>,
    pub portal_sector_links: Vec<SectorLink>,
    pub terrain_count: i32,
    pub has_state_dict: bool,
    pub state_dict_entries: Vec<String>,
    pub state_version: i32,
    pub world_info: WorldInfo,
    pub background_color: u32,
    pub has_nfid: bool,
    pub next_entity_id: u32,
    pub bg_viewer_id: i32,
    pub backdrop: BackdropParams,
    pub backdrop_object: String,
    pub view_focus: Placement3D,
    pub view_target_dist: f32,
    pub thumb_focus: Option<(Placement3D, f32)>,
    pub entity_by_id: bool,
    pub entities: Vec<EntityInstance>,
    pub has_enor: bool,
    pub entity_order: Vec<u32>,
    pub has_esl2: bool,
    pub entity_sector_links: Vec<EntitySectorLink>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissionMeta {
    pub title: String,
    pub faction: i32,
    pub mission_order: i32,
    pub briefing: String,
    pub objective: String,
    pub thumbnail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldInfo {
    pub has_dtrs: bool,
    pub world_name: String,
    pub spawn_flags: u32,
    pub description: String,
    pub has_ssm3: bool,
    pub missions: Vec<MissionMeta>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackdropParams {
    pub up_file: String,
    pub front_file: String,
    pub right_file: String,
    pub params: [f32; 12],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Brush {
    pub version: i32,
    pub mips: Vec<BrushMip>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrushMip {
    pub max_distance: f32,
    pub sectors: Vec<BrushSector>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrushSector {
    pub version: i32,
    pub name: String,
    pub color: u32,
    pub ambient: u32,
    pub flags: u32,
    pub flags2: u32,
    pub vis_flags: u32,
    pub vertices: Vec<[f64; 3]>,
    pub planes: Vec<Plane3d>,
    pub edges: Vec<[i32; 2]>,
    pub polygons: Vec<BrushPolygon>,
    pub bsp_nodes: Vec<BspNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrushPolygon {
    pub plane_index: i32,
    pub color: u32,
    pub flags: u32,
    pub textures: [BrushTextureLayer; 3],
    pub properties: BrushPolygonProperties,
    pub poly_edges: Vec<u32>,
    pub tri_verts: Vec<i32>,
    pub tri_elems: Vec<i32>,
    pub shadow_map: ShadowMapMeta,
    pub shadow_color: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BrushTextureLayer {
    pub texture_file: String,
    pub u_on_s: f32,
    pub u_on_t: f32,
    pub v_on_s: f32,
    pub v_on_t: f32,
    pub u_offset: f32,
    pub v_offset: f32,
    pub scroll: u8,
    pub blend: u8,
    pub tex_flags: u8,
    pub dummy: u8,
    pub tex_color: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BrushPolygonProperties {
    pub surface_type: u8,
    pub illumination_type: u8,
    pub shadow_blend: u8,
    pub mirror_type: u8,
    pub gradient_type: u8,
    pub shadow_cluster_size: i8,
    pub pretender_distance: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowMapMeta {
    pub tag: [u8; 4],
    pub flags: u32,
    pub first_mip_level: i32,
    pub mex_offset_x: i32,
    pub mex_offset_y: i32,
    pub mex_width: i32,
    pub mex_height: i32,
    pub layer_chunk: Option<[u8; 4]>,
    pub poly_size_u: i32,
    pub poly_size_v: i32,
    pub layers: Vec<ShadowLayerMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowLayerMeta {
    pub flags: u32,
    pub mask_bits_or_bytes: i32,
    pub min_u: i32,
    pub min_v: i32,
    pub size_u: i32,
    pub size_v: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BspNode {
    pub split_plane: Plane3d,
    pub location: i32,
    pub front_index: i32,
    pub back_index: i32,
    pub plane_tag: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectorLink {
    pub sector_index: i32,
    pub polygon_indices: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntitySectorLink {
    pub sector_index: i32,
    pub entity_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityInstance {
    pub entity_id: u32,
    pub class_file: String,
    pub placement: Placement3D,
    pub render_type: u32,
    pub physics_flags: u32,
    pub collision_flags: u32,
    pub spawn_flags: u32,
    pub flags: u32,
    pub rotation: [f32; 9],
    pub brush_index: Option<i32>,
    pub terrain_index: Option<i32>,
    pub model: Option<ModelObjectRef>,
    pub parent: Option<(i32, Placement3D)>,
    pub properties: Vec<EntityProperty>,
    pub has_ligh: bool,
    pub light_layers: Vec<[i32; 5]>,
    pub trailer_bytes: Vec<u8>,
    pub trailer_bytes_skipped: usize,
}

impl EntityInstance {
    /// Returns the first non-empty string property value (`String` or `StringTrans`) as a display name.
    pub fn display_name(&self) -> Option<&str> {
        for prop in &self.properties {
            match &prop.value {
                PropertyValue::String(s) | PropertyValue::StringTrans(s) if !s.is_empty() => {
                    return Some(s.as_str());
                }
                _ => {}
            }
        }
        None
    }
}

/// Converts Serious Engine 1 Euler angles `(heading, pitch, bank)` in degrees
/// to a row-major 3x3 rotation matrix.
pub fn angles_to_rotation_matrix(angles: [f32; 3]) -> [f32; 9] {
    let (sh, ch) = angles[0].to_radians().sin_cos();
    let (sp, cp) = angles[1].to_radians().sin_cos();
    let (sb, cb) = angles[2].to_radians().sin_cos();
    [
        ch * cb + sh * sp * sb,
        -ch * sb + sh * sp * cb,
        sh * cp,
        cp * sb,
        cp * cb,
        -sp,
        -sh * cb + ch * sp * sb,
        sh * sb + ch * sp * cb,
        ch * cp,
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntityProperty {
    pub id: u32,
    pub prop_type: u8,
    pub value: PropertyValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PropertyValue {
    Enum(i32),
    Bool(bool),
    Float(f32),
    Color(u32),
    String(String),
    Range(f32),
    EntityPtr(i32),
    FileName(String),
    Index(i32),
    Animation(i32),
    IlluminationType(i32),
    FloatAABBox3D(AaBBox3f),
    Angle(f32),
    Float3D([f32; 3]),
    Angle3D([f32; 3]),
    FloatPlane3D(Plane3f),
    ModelObject(ModelObjectRef),
    Placement3D(Placement3D),
    AnimObject {
        texture_file: String,
        anim: AnimObjectRef,
    },
    FileNameNoDep(String),
    SoundObject(SoundObjectRef),
    StringTrans(String),
    FloatQuat3D([f32; 4]),
    FloatMatrix3D([f32; 9]),
    Flags(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct AnimObjectRef {
    pub has_anob: bool,
    pub tm_anim_start: f32,
    pub current_anim: i32,
    pub last_anim: i32,
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextureObjectRef {
    pub texture_file: String,
    pub anim: AnimObjectRef,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelAttachmentRef {
    pub position_idx: i32,
    pub relative_placement: Placement3D,
    pub model: ModelObjectRef,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelObjectRef {
    pub model_file: String,
    pub anim: AnimObjectRef,
    pub blend_color: Option<u32>,
    pub patch_mask: u32,
    pub stretch: [f32; 3],
    pub color_mask: u32,
    pub textures: Vec<TextureObjectRef>,
    pub attachments: Vec<ModelAttachmentRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoundObjectRef {
    pub sound_file: String,
    pub raw_params: [u8; 80],
}

/// Filename dictionary scope (`DPOS` / `DICT ... DEND`).
struct DictScope {
    enabled: bool,
    entries: Vec<String>,
    dict_end_pos: Option<usize>,
}

impl DictScope {
    fn begin(r: &mut Reader<'_>) -> Result<Self> {
        if r.peek_tag() == Some(*b"DIMP") {
            return Err(r.err("DIMP external dictionary import is not supported"));
        }
        if r.peek_tag() != Some(*b"DPOS") {
            return Ok(Self {
                enabled: false,
                entries: Vec::new(),
                dict_end_pos: None,
            });
        }
        r.expect_tag(*b"DPOS")?;
        let off_pos = r.pos();
        let dict_offset = r.read_i32()?;
        if dict_offset < 0 || (dict_offset as usize) > r.len() {
            return Err(r.err_at(
                off_pos,
                format!(
                    "invalid DPOS dictionary offset: {dict_offset} (file len {})",
                    r.len()
                ),
            ));
        }

        let resume_pos = r.pos();
        r.set_pos(dict_offset as usize)?;

        r.expect_tag(*b"DICT")?;
        let count_pos = r.pos();
        let count = r.read_i32()?;
        if count < 0 {
            return Err(r.err_at(count_pos, format!("negative DICT entry count: {count}")));
        }
        let mut entries = Vec::with_capacity(count as usize);
        for _ in 0..count {
            entries.push(r.read_dfnm()?);
        }
        r.expect_tag(*b"DEND")?;
        let dict_end_pos = r.pos();

        r.set_pos(resume_pos)?;
        Ok(Self {
            enabled: true,
            entries,
            dict_end_pos: Some(dict_end_pos),
        })
    }

    fn end(self, r: &mut Reader<'_>) -> Result<()> {
        if let Some(end_pos) = self.dict_end_pos {
            r.set_pos(end_pos)?;
        }
        Ok(())
    }

    fn read_filename(&self, r: &mut Reader<'_>) -> Result<String> {
        if self.enabled {
            let idx_pos = r.pos();
            let idx = r.read_i32()?;
            if idx < 0 || (idx as usize) >= self.entries.len() {
                return Err(r.err_at(
                    idx_pos,
                    format!(
                        "dictionary filename index {idx} out of range (dict len {})",
                        self.entries.len()
                    ),
                ));
            }
            Ok(self.entries[idx as usize].clone())
        } else {
            r.read_dfnm()
        }
    }
}

/// Decodes a Windows-1252 byte slice bijectively to a UTF-8 `String` (preserving all 256 byte values).
pub(crate) fn decode_cp1252(bytes: &[u8]) -> String {
    const CP1252_80_9F: [char; 32] = [
        '\u{20AC}', '\u{0081}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}',
        '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{008D}',
        '\u{017D}', '\u{008F}', '\u{0090}', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
        '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
        '\u{0153}', '\u{009D}', '\u{017E}', '\u{0178}',
    ];
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if (0x80..=0x9F).contains(&b) {
            out.push(CP1252_80_9F[(b - 0x80) as usize]);
        } else {
            out.push(b as char);
        }
    }
    out
}

/// Encodes a UTF-8 string back to Windows-1252 bytes (inverse of [`decode_cp1252`]).
pub(crate) fn encode_cp1252(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for ch in s.chars() {
        let b = match ch {
            '\u{0000}'..='\u{007F}' | '\u{00A0}'..='\u{00FF}' => ch as u8,
            '\u{0081}' | '\u{008D}' | '\u{008F}' | '\u{0090}' | '\u{009D}' => ch as u8,
            '\u{20AC}' => 0x80,
            '\u{201A}' => 0x82,
            '\u{0192}' => 0x83,
            '\u{201E}' => 0x84,
            '\u{2026}' => 0x85,
            '\u{2020}' => 0x86,
            '\u{2021}' => 0x87,
            '\u{02C6}' => 0x88,
            '\u{2030}' => 0x89,
            '\u{0160}' => 0x8A,
            '\u{2039}' => 0x8B,
            '\u{0152}' => 0x8C,
            '\u{017D}' => 0x8E,
            '\u{2018}' => 0x91,
            '\u{2019}' => 0x92,
            '\u{201C}' => 0x93,
            '\u{201D}' => 0x94,
            '\u{2022}' => 0x95,
            '\u{2013}' => 0x96,
            '\u{2014}' => 0x97,
            '\u{02DC}' => 0x98,
            '\u{2122}' => 0x99,
            '\u{0161}' => 0x9A,
            '\u{203A}' => 0x9B,
            '\u{0153}' => 0x9C,
            '\u{017E}' => 0x9E,
            '\u{0178}' => 0x9F,
            other => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(other.encode_utf8(&mut buf).as_bytes());
                continue;
            }
        };
        out.push(b);
    }
    out
}

fn read_wld_string(r: &mut Reader<'_>) -> Result<String> {
    let len_offset = r.pos();
    let len = r.read_i32()?;
    if len < 0 {
        return Err(r.err_at(len_offset, format!("negative string length: {len}")));
    }
    let bytes = r.read_bytes(len as usize)?;
    Ok(decode_cp1252(bytes))
}

fn read_world_info(
    r: &mut Reader<'_>,
    maybe_description: bool,
    dict: Option<&DictScope>,
) -> Result<WorldInfo> {
    if r.peek_tag() == Some(*b"WLIF") {
        r.expect_tag(*b"WLIF")?;
        let has_dtrs = if r.peek_tag() == Some(*b"DTRS") {
            r.expect_tag(*b"DTRS")?;
            true
        } else {
            false
        };
        let world_name = read_wld_string(r)?;
        let spawn_flags = r.read_u32()?;
        let description = read_wld_string(r)?;
        let (has_ssm3, missions) = if r.peek_tag() == Some(*b"SSM3") {
            r.expect_tag(*b"SSM3")?;
            let mc_pos = r.pos();
            let mission_count = r.read_i32()?;
            if mission_count < 0 {
                return Err(r.err_at(
                    mc_pos,
                    format!("negative SSM3 mission_count: {mission_count}"),
                ));
            }
            let mut list = Vec::with_capacity(mission_count as usize);
            for _ in 0..mission_count {
                let title = read_wld_string(r)?;
                let faction = r.read_i32()?;
                let mission_order = r.read_i32()?;
                let briefing = read_wld_string(r)?;
                let objective = read_wld_string(r)?;
                let thumbnail = if let Some(d) = dict {
                    d.read_filename(r)?
                } else {
                    r.read_dfnm()?
                };
                list.push(MissionMeta {
                    title,
                    faction,
                    mission_order,
                    briefing,
                    objective,
                    thumbnail,
                });
            }
            (true, list)
        } else {
            (false, Vec::new())
        };
        Ok(WorldInfo {
            has_dtrs,
            world_name,
            spawn_flags,
            description,
            has_ssm3,
            missions,
        })
    } else if maybe_description {
        let description = read_wld_string(r)?;
        Ok(WorldInfo {
            has_dtrs: false,
            world_name: String::new(),
            spawn_flags: 0,
            description,
            has_ssm3: false,
            missions: Vec::new(),
        })
    } else {
        Ok(WorldInfo {
            has_dtrs: false,
            world_name: String::new(),
            spawn_flags: 0,
            description: String::new(),
            has_ssm3: false,
            missions: Vec::new(),
        })
    }
}

fn read_texture_layer(r: &mut Reader<'_>, dict: &DictScope) -> Result<BrushTextureLayer> {
    let texture_file = dict.read_filename(r)?;
    let u_on_s = r.read_f32()?;
    let u_on_t = r.read_f32()?;
    let v_on_s = r.read_f32()?;
    let v_on_t = r.read_f32()?;
    let u_offset = r.read_f32()?;
    let v_offset = r.read_f32()?;
    let scroll = r.read_u8()?;
    let blend = r.read_u8()?;
    let tex_flags = r.read_u8()?;
    let dummy = r.read_u8()?;
    let tex_color = r.read_u32()?;
    Ok(BrushTextureLayer {
        texture_file,
        u_on_s,
        u_on_t,
        v_on_s,
        v_on_t,
        u_offset,
        v_offset,
        scroll,
        blend,
        tex_flags,
        dummy,
        tex_color,
    })
}

fn read_polygon_properties(r: &mut Reader<'_>) -> Result<BrushPolygonProperties> {
    Ok(BrushPolygonProperties {
        surface_type: r.read_u8()?,
        illumination_type: r.read_u8()?,
        shadow_blend: r.read_u8()?,
        mirror_type: r.read_u8()?,
        gradient_type: r.read_u8()?,
        shadow_cluster_size: r.read_i8()?,
        pretender_distance: r.read_u16()?,
    })
}

fn read_shadow_map(r: &mut Reader<'_>) -> Result<ShadowMapMeta> {
    let tag_pos = r.pos();
    let tag = r.read_tag()?;
    if tag != *b"LSHM" && tag != *b"CTSM" {
        return Err(r.err_at(
            tag_pos,
            format!(
                "expected shadow map tag 'LSHM' or 'CTSM', got {}",
                format_tag(tag)
            ),
        ));
    }
    let flags = r.read_u32()?;
    let first_mip_level = r.read_i32()?;
    let mex_offset_x = r.read_i32()?;
    let mex_offset_y = r.read_i32()?;
    let mex_width = r.read_i32()?;
    let mex_height = r.read_i32()?;

    let mut layer_chunk = None;
    let mut poly_size_u = 0;
    let mut poly_size_v = 0;
    let mut layers = Vec::new();

    match r.peek_tag() {
        Some(t) if t == *b"SHAL" => {
            r.expect_tag(*b"SHAL")?;
            layer_chunk = Some(t);
            let ver_pos = r.pos();
            let version = r.read_i32()?;
            if version != 1 {
                return Err(r.err_at(ver_pos, format!("unsupported SHAL version: {version}")));
            }
            poly_size_u = r.read_i32()?;
            poly_size_v = r.read_i32()?;
            let lc_pos = r.pos();
            let layer_count = r.read_i32()?;
            if layer_count < 0 {
                return Err(r.err_at(lc_pos, format!("negative SHAL layer count: {layer_count}")));
            }
            layers.reserve(layer_count as usize);
            for _ in 0..layer_count {
                let layer_flags = r.read_u32()?;
                let sp_pos = r.pos();
                let size_in_pixels = r.read_i32()?;
                if size_in_pixels < 0 {
                    return Err(r.err_at(
                        sp_pos,
                        format!("negative SHAL mask size_in_pixels: {size_in_pixels}"),
                    ));
                }
                if size_in_pixels != 0 {
                    let byte_len = (size_in_pixels as usize).div_ceil(8);
                    r.skip(byte_len)?;
                }
                let min_u = r.read_i32()?;
                let min_v = r.read_i32()?;
                let size_u = r.read_i32()?;
                let size_v = r.read_i32()?;
                layers.push(ShadowLayerMeta {
                    flags: layer_flags,
                    mask_bits_or_bytes: size_in_pixels,
                    min_u,
                    min_v,
                    size_u,
                    size_v,
                });
            }
        }
        Some(t) if t == *b"SHLA" => {
            r.expect_tag(*b"SHLA")?;
            layer_chunk = Some(t);
            poly_size_u = r.read_i32()?;
            poly_size_v = r.read_i32()?;
            let lc_pos = r.pos();
            let layer_count = r.read_i32()?;
            if layer_count < 0 {
                return Err(r.err_at(lc_pos, format!("negative SHLA layer count: {layer_count}")));
            }
            layers.reserve(layer_count as usize);
            for _ in 0..layer_count {
                let layer_flags = r.read_u32()?;
                let ms_pos = r.pos();
                let mask_size = r.read_i32()?;
                if mask_size < 0 {
                    return Err(r.err_at(ms_pos, format!("negative SHLA mask_size: {mask_size}")));
                }
                r.skip(mask_size as usize)?;
                let min_u = r.read_i32()?;
                let min_v = r.read_i32()?;
                let size_u = r.read_i32()?;
                let size_v = r.read_i32()?;
                layers.push(ShadowLayerMeta {
                    flags: layer_flags,
                    mask_bits_or_bytes: mask_size,
                    min_u,
                    min_v,
                    size_u,
                    size_v,
                });
            }
        }
        Some(t) if t == *b"SHLY" => {
            r.expect_tag(*b"SHLY")?;
            layer_chunk = Some(t);
            let lc_pos = r.pos();
            let layer_count = r.read_i32()?;
            if layer_count < 0 {
                return Err(r.err_at(lc_pos, format!("negative SHLY layer count: {layer_count}")));
            }
            layers.reserve(layer_count as usize);
            for _ in 0..layer_count {
                let layer_flags = r.read_u32()?;
                let ms_pos = r.pos();
                let mask_size = r.read_i32()?;
                if mask_size < 0 {
                    return Err(r.err_at(ms_pos, format!("negative SHLY mask_size: {mask_size}")));
                }
                r.skip(mask_size as usize)?;
                let (min_u, min_v, size_u, size_v) = if (layer_flags & 0x02) != 0 {
                    (r.read_i32()?, r.read_i32()?, r.read_i32()?, r.read_i32()?)
                } else {
                    (0, 0, 0, 0)
                };
                layers.push(ShadowLayerMeta {
                    flags: layer_flags,
                    mask_bits_or_bytes: mask_size,
                    min_u,
                    min_v,
                    size_u,
                    size_v,
                });
            }
        }
        _ => {}
    }

    Ok(ShadowMapMeta {
        tag,
        flags,
        first_mip_level,
        mex_offset_x,
        mex_offset_y,
        mex_width,
        mex_height,
        layer_chunk,
        poly_size_u,
        poly_size_v,
        layers,
    })
}

fn read_bsp_tree(r: &mut Reader<'_>) -> Result<Vec<BspNode>> {
    r.expect_tag(*b"BSP0")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 1 {
        return Err(r.err_at(ver_pos, format!("unsupported BSP0 version: {version}")));
    }
    let size_pos = r.pos();
    let byte_size = r.read_i32()?;
    if byte_size < 4 {
        return Err(r.err_at(size_pos, format!("invalid BSP0 byte_size: {byte_size}")));
    }
    let payload_start = r.pos();
    let nc_pos = r.pos();
    let node_count = r.read_i32()?;
    if node_count < 0 {
        return Err(r.err_at(nc_pos, format!("negative BSP0 node_count: {node_count}")));
    }
    let expected_size = 4usize
        .checked_add((node_count as usize).saturating_mul(48))
        .ok_or_else(|| r.err_at(nc_pos, "BSP0 size overflow"))?;
    if byte_size as usize != expected_size {
        return Err(r.err_at(
            size_pos,
            format!(
                "BSP0 byte_size mismatch: header says {byte_size}, expected {expected_size} for {node_count} nodes"
            ),
        ));
    }
    let mut nodes = Vec::with_capacity(node_count as usize);
    for _ in 0..node_count {
        let split_plane = r.read_plane_f64()?;
        let location = r.read_i32()?;
        let front_index = r.read_i32()?;
        let back_index = r.read_i32()?;
        let plane_tag = r.read_u32()?;
        nodes.push(BspNode {
            split_plane,
            location,
            front_index,
            back_index,
            plane_tag,
        });
    }
    let consumed = r.pos() - payload_start;
    if consumed != byte_size as usize {
        return Err(r.err(format!(
            "BSP0 payload consumed {consumed} bytes, expected {byte_size}"
        )));
    }
    r.expect_tag(*b"BSPE")?;
    Ok(nodes)
}

fn read_brush_sector(r: &mut Reader<'_>, dict: &DictScope) -> Result<BrushSector> {
    let bsc_version = if r.peek_tag() == Some(*b"BSC ") {
        r.expect_tag(*b"BSC ")?;
        r.read_i32()?
    } else {
        0
    };
    let name = if bsc_version >= 1 {
        r.read_string()?
    } else {
        String::new()
    };
    let color = r.read_u32()?;
    let ambient = r.read_u32()?;
    let flags = r.read_u32()?;
    let flags2 = if bsc_version >= 2 { r.read_u32()? } else { 0 };
    let vis_flags = if bsc_version >= 3 { r.read_u32()? } else { 0 };

    // Vertices
    r.expect_tag(*b"VTXs")?;
    let vc_pos = r.pos();
    let vertex_count = r.read_i32()?;
    if vertex_count < 0 {
        return Err(r.err_at(vc_pos, format!("negative VTXs count: {vertex_count}")));
    }
    let mut vertices = Vec::with_capacity(vertex_count as usize);
    for _ in 0..vertex_count {
        vertices.push(r.read_vec3_f64()?);
    }

    // Planes
    r.expect_tag(*b"PLNs")?;
    let pc_pos = r.pos();
    let plane_count = r.read_i32()?;
    if plane_count < 0 {
        return Err(r.err_at(pc_pos, format!("negative PLNs count: {plane_count}")));
    }
    let mut planes = Vec::with_capacity(plane_count as usize);
    for _ in 0..plane_count {
        planes.push(r.read_plane_f64()?);
    }

    // Edges
    r.expect_tag(*b"EDGs")?;
    let ec_pos = r.pos();
    let edge_count = r.read_i32()?;
    if edge_count < 0 {
        return Err(r.err_at(ec_pos, format!("negative EDGs count: {edge_count}")));
    }
    let mut edges = Vec::with_capacity(edge_count as usize);
    for _ in 0..edge_count {
        edges.push([r.read_i32()?, r.read_i32()?]);
    }

    // Polygons
    r.expect_tag(*b"BPOs")?;
    let bv_pos = r.pos();
    let bpo_version = r.read_i32()?;
    if !(1..=4).contains(&bpo_version) {
        return Err(r.err_at(bv_pos, format!("unsupported BPOs version: {bpo_version}")));
    }
    let poly_count_pos = r.pos();
    let polygon_count = r.read_i32()?;
    if polygon_count < 0 {
        return Err(r.err_at(
            poly_count_pos,
            format!("negative BPOs count: {polygon_count}"),
        ));
    }
    let mut polygons = Vec::with_capacity(polygon_count as usize);
    for _ in 0..polygon_count {
        if bpo_version == 1 {
            let tex0 = dict.read_filename(r)?;
            let tex1 = dict.read_filename(r)?;
            let color = r.read_u32()?;
            let mut pflags = r.read_u32()?;
            if (pflags & 0x0000_0007) != 0 {
                pflags |= BPOF_PORTAL;
            }
            let _rot = r.read_f32()?;
            let off_u = r.read_f32()?;
            let off_v = r.read_f32()?;
            let properties = read_polygon_properties(r)?;
            let pec_pos = r.pos();
            let poly_edge_count = r.read_i32()?;
            if poly_edge_count < 0 {
                return Err(r.err_at(
                    pec_pos,
                    format!("negative poly_edge_count: {poly_edge_count}"),
                ));
            }
            let mut poly_edges = Vec::with_capacity(poly_edge_count as usize);
            for _ in 0..poly_edge_count {
                poly_edges.push(r.read_u32()?);
            }
            let shadow_map = read_shadow_map(r)?;
            let _dummy = r.read_u8()?;
            let textures = [
                BrushTextureLayer {
                    texture_file: tex0,
                    u_offset: off_u,
                    v_offset: off_v,
                    ..Default::default()
                },
                BrushTextureLayer {
                    texture_file: tex1,
                    ..Default::default()
                },
                BrushTextureLayer::default(),
            ];
            polygons.push(BrushPolygon {
                plane_index: 0,
                color,
                flags: pflags,
                textures,
                properties,
                poly_edges,
                tri_verts: Vec::new(),
                tri_elems: Vec::new(),
                shadow_map,
                shadow_color: 0,
            });
        } else {
            let plane_index = r.read_i32()?;
            let color = r.read_u32()?;
            let mut pflags = r.read_u32()?;
            if bpo_version < 3 && (pflags & 0x0000_0007) != 0 {
                pflags |= BPOF_PORTAL;
            }
            let t0 = read_texture_layer(r, dict)?;
            let t1 = read_texture_layer(r, dict)?;
            let t2 = read_texture_layer(r, dict)?;
            let properties = read_polygon_properties(r)?;
            let pec_pos = r.pos();
            let poly_edge_count = r.read_i32()?;
            if poly_edge_count < 0 {
                return Err(r.err_at(
                    pec_pos,
                    format!("negative poly_edge_count: {poly_edge_count}"),
                ));
            }
            let mut poly_edges = Vec::with_capacity(poly_edge_count as usize);
            for _ in 0..poly_edge_count {
                poly_edges.push(r.read_u32()?);
            }
            let (tri_verts, tri_elems) = if bpo_version >= 4 {
                let tvc_pos = r.pos();
                let tri_vert_count = r.read_i32()?;
                if tri_vert_count < 0 {
                    return Err(r.err_at(
                        tvc_pos,
                        format!("negative tri_vert_count: {tri_vert_count}"),
                    ));
                }
                let mut tv = Vec::with_capacity(tri_vert_count as usize);
                for _ in 0..tri_vert_count {
                    tv.push(r.read_i32()?);
                }
                let tec_pos = r.pos();
                let tri_elem_count = r.read_i32()?;
                if tri_elem_count < 0 {
                    return Err(r.err_at(
                        tec_pos,
                        format!("negative tri_elem_count: {tri_elem_count}"),
                    ));
                }
                let mut te = Vec::with_capacity(tri_elem_count as usize);
                for _ in 0..tri_elem_count {
                    te.push(r.read_i32()?);
                }
                (tv, te)
            } else {
                (Vec::new(), Vec::new())
            };
            let shadow_map = read_shadow_map(r)?;
            let shadow_color = r.read_u32()?;
            polygons.push(BrushPolygon {
                plane_index,
                color,
                flags: pflags,
                textures: [t0, t1, t2],
                properties,
                poly_edges,
                tri_verts,
                tri_elems,
                shadow_map,
                shadow_color,
            });
        }
    }

    let bsp_nodes = if r.peek_tag() == Some(*b"BSP0") {
        read_bsp_tree(r)?
    } else {
        Vec::new()
    };

    Ok(BrushSector {
        version: bsc_version,
        name,
        color,
        ambient,
        flags,
        flags2,
        vis_flags,
        vertices,
        planes,
        edges,
        polygons,
        bsp_nodes,
    })
}

fn read_brush(r: &mut Reader<'_>, dict: &DictScope) -> Result<Brush> {
    r.expect_tag(*b"BR3D")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 13 && version != 14 {
        return Err(r.err_at(ver_pos, format!("unsupported BR3D version: {version}")));
    }
    let mc_pos = r.pos();
    let mip_count = r.read_i32()?;
    if mip_count < 0 {
        return Err(r.err_at(mc_pos, format!("negative BR3D mip_count: {mip_count}")));
    }
    let mut mips = Vec::with_capacity(mip_count as usize);
    for _ in 0..mip_count {
        let max_distance = if version == 14 {
            if r.peek_tag() == Some(*b"BRMP") {
                r.expect_tag(*b"BRMP")?;
                r.read_f32()?
            } else {
                let factor = r.read_f32()?;
                if factor == 100.0 {
                    1.0e6
                } else {
                    let f = 640.0 / (2.0 * (45.0_f32.to_radians()).tan());
                    f * 2.0_f32.powf(factor) / 1024.0
                }
            }
        } else {
            1.0e6
        };
        let sc_pos = r.pos();
        let sector_count = r.read_i32()?;
        if sector_count < 0 {
            return Err(r.err_at(
                sc_pos,
                format!("negative BRMP sector_count: {sector_count}"),
            ));
        }
        let mut sectors = Vec::with_capacity(sector_count as usize);
        for _ in 0..sector_count {
            sectors.push(read_brush_sector(r, dict)?);
        }
        mips.push(BrushMip {
            max_distance,
            sectors,
        });
    }
    r.expect_tag(*b"BREN")?;
    Ok(Brush { version, mips })
}

fn read_portal_sector_links(r: &mut Reader<'_>) -> Result<Vec<SectorLink>> {
    r.expect_tag(*b"PSLS")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 1 {
        return Err(r.err_at(ver_pos, format!("unsupported PSLS version: {version}")));
    }
    let size_pos = r.pos();
    let chunk_size = r.read_i32()?;
    if chunk_size < 0 {
        return Err(r.err_at(size_pos, format!("negative PSLS chunk_size: {chunk_size}")));
    }
    let start = r.pos();
    let mut links = Vec::new();
    loop {
        let sector_idx = r.read_i32()?;
        if sector_idx == -1 {
            break;
        }
        let lc_pos = r.pos();
        let link_count = r.read_i32()?;
        if link_count < 0 {
            return Err(r.err_at(lc_pos, format!("negative PSLS link_count: {link_count}")));
        }
        let mut polygon_indices = Vec::with_capacity(link_count as usize);
        for _ in 0..link_count {
            polygon_indices.push(r.read_i32()?);
        }
        links.push(SectorLink {
            sector_index: sector_idx,
            polygon_indices,
        });
    }
    let consumed = r.pos() - start;
    if consumed != chunk_size as usize {
        return Err(r.err_at(
            size_pos,
            format!("PSLS consumed {consumed} bytes, header chunk_size is {chunk_size}"),
        ));
    }
    r.expect_tag(*b"PSLE")?;
    Ok(links)
}

fn read_entity_sector_links(r: &mut Reader<'_>) -> Result<Vec<EntitySectorLink>> {
    r.expect_tag(*b"ESL2")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 1 {
        return Err(r.err_at(ver_pos, format!("unsupported ESL2 version: {version}")));
    }
    let size_pos = r.pos();
    let chunk_size = r.read_i32()?;
    if chunk_size < 0 {
        return Err(r.err_at(size_pos, format!("negative ESL2 chunk_size: {chunk_size}")));
    }
    let start = r.pos();
    let mut links = Vec::new();
    loop {
        let sector_idx = r.read_i32()?;
        if sector_idx == -1 {
            break;
        }
        let lc_pos = r.pos();
        let link_count = r.read_i32()?;
        if link_count < 0 {
            return Err(r.err_at(lc_pos, format!("negative ESL2 link_count: {link_count}")));
        }
        let mut entity_ids = Vec::with_capacity(link_count as usize);
        for _ in 0..link_count {
            entity_ids.push(r.read_u32()?);
        }
        links.push(EntitySectorLink {
            sector_index: sector_idx,
            entity_ids,
        });
    }
    let consumed = r.pos() - start;
    if consumed != chunk_size as usize {
        return Err(r.err_at(
            size_pos,
            format!("ESL2 consumed {consumed} bytes, header chunk_size is {chunk_size}"),
        ));
    }
    r.expect_tag(*b"ESLE")?;
    Ok(links)
}

fn read_anim_object(r: &mut Reader<'_>) -> Result<AnimObjectRef> {
    if r.peek_tag() == Some(*b"ANOB") {
        r.expect_tag(*b"ANOB")?;
        let tm_anim_start = r.read_f32()?;
        let current_anim = r.read_i32()?;
        let last_anim = r.read_i32()?;
        let flags = r.read_u32()?;
        Ok(AnimObjectRef {
            has_anob: true,
            tm_anim_start,
            current_anim,
            last_anim,
            flags,
        })
    } else {
        let tm_anim_start = r.read_f32()?;
        let current_anim = r.read_i32()?;
        Ok(AnimObjectRef {
            has_anob: false,
            tm_anim_start,
            current_anim,
            last_anim: 0,
            flags: 0,
        })
    }
}

fn read_texture_object(r: &mut Reader<'_>, dict: &DictScope) -> Result<TextureObjectRef> {
    let texture_file = dict.read_filename(r)?;
    let anim = read_anim_object(r)?;
    Ok(TextureObjectRef { texture_file, anim })
}

fn read_model_object(r: &mut Reader<'_>, dict: &DictScope) -> Result<ModelObjectRef> {
    let model_file = dict.read_filename(r)?;
    let anim = read_anim_object(r)?;
    let blend_color = if r.peek_tag() == Some(*b"MODT") {
        r.expect_tag(*b"MODT")?;
        Some(r.read_u32()?)
    } else {
        None
    };
    let patch_mask = r.read_u32()?;
    let stretch = r.read_vec3_f32()?;
    let color_mask = r.read_u32()?;
    let textures = if r.peek_tag() == Some(*b"MTEX") {
        r.expect_tag(*b"MTEX")?;
        vec![
            read_texture_object(r, dict)?,
            read_texture_object(r, dict)?,
            read_texture_object(r, dict)?,
            read_texture_object(r, dict)?,
        ]
    } else {
        vec![read_texture_object(r, dict)?]
    };
    let attachments = if r.peek_tag() == Some(*b"ATCH") {
        r.expect_tag(*b"ATCH")?;
        let ac_pos = r.pos();
        let count = r.read_i32()?;
        if count < 0 {
            return Err(r.err_at(ac_pos, format!("negative ATCH count: {count}")));
        }
        let mut atts = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let position_idx = r.read_i32()?;
            let relative_placement = r.read_placement()?;
            let model = read_model_object(r, dict)?;
            atts.push(ModelAttachmentRef {
                position_idx,
                relative_placement,
                model,
            });
        }
        atts
    } else {
        Vec::new()
    };

    Ok(ModelObjectRef {
        model_file,
        anim,
        blend_color,
        patch_mask,
        stretch,
        color_mask,
        textures,
        attachments,
    })
}

fn read_sound_object(r: &mut Reader<'_>, dict: &DictScope) -> Result<SoundObjectRef> {
    let sound_file = dict.read_filename(r)?;
    // 80 bytes after filename per Section 7.4:
    // 2*i32 + 2*f32 + 2*i32 + 6*f32 + 2*i16 + 7*f32 = 8 + 8 + 8 + 24 + 4 + 28 = 80
    let raw_params = r.read_array::<80>()?;
    Ok(SoundObjectRef {
        sound_file,
        raw_params,
    })
}

fn read_properties(r: &mut Reader<'_>, dict: &DictScope) -> Result<Vec<EntityProperty>> {
    r.expect_tag(*b"PRPS")?;
    let pc_pos = r.pos();
    let prop_count = r.read_i32()?;
    if prop_count < 0 {
        return Err(r.err_at(pc_pos, format!("negative PRPS prop_count: {prop_count}")));
    }
    let mut props = Vec::with_capacity(prop_count as usize);
    for _ in 0..prop_count {
        let entry_pos = r.pos();
        let id_and_type = r.read_u32()?;
        let prop_type = (id_and_type & 0x0000_00FF) as u8;
        let id = id_and_type >> 8;
        let value = match prop_type {
            EPT_ENUM => PropertyValue::Enum(r.read_i32()?),
            EPT_BOOL => PropertyValue::Bool(r.read_i32()? != 0),
            EPT_FLOAT => PropertyValue::Float(r.read_f32()?),
            EPT_COLOR => PropertyValue::Color(r.read_u32()?),
            EPT_STRING => PropertyValue::String(read_wld_string(r)?),
            EPT_RANGE => PropertyValue::Range(r.read_f32()?),
            EPT_ENTITYPTR => PropertyValue::EntityPtr(r.read_i32()?),
            EPT_FILENAME => PropertyValue::FileName(dict.read_filename(r)?),
            EPT_INDEX => PropertyValue::Index(r.read_i32()?),
            EPT_ANIMATION => PropertyValue::Animation(r.read_i32()?),
            EPT_ILLUMINATIONTYPE => PropertyValue::IlluminationType(r.read_i32()?),
            EPT_FLOATAABBOX3D => PropertyValue::FloatAABBox3D(r.read_aabbox_f32()?),
            EPT_ANGLE => PropertyValue::Angle(r.read_f32()?),
            EPT_FLOAT3D => PropertyValue::Float3D(r.read_vec3_f32()?),
            EPT_ANGLE3D => PropertyValue::Angle3D(r.read_vec3_f32()?),
            EPT_FLOATPLANE3D => PropertyValue::FloatPlane3D(r.read_plane_f32()?),
            EPT_MODELOBJECT => PropertyValue::ModelObject(read_model_object(r, dict)?),
            EPT_PLACEMENT3D => PropertyValue::Placement3D(r.read_placement()?),
            EPT_ANIMOBJECT => {
                let texture_file = dict.read_filename(r)?;
                let anim = read_anim_object(r)?;
                PropertyValue::AnimObject { texture_file, anim }
            }
            EPT_FILENAMENODEP => PropertyValue::FileNameNoDep(r.read_string()?),
            EPT_SOUNDOBJECT => PropertyValue::SoundObject(read_sound_object(r, dict)?),
            EPT_STRINGTRANS => {
                r.expect_tag(*b"DTRS")?;
                PropertyValue::StringTrans(read_wld_string(r)?)
            }
            EPT_FLOATQUAT3D => PropertyValue::FloatQuat3D(r.read_quat_f32()?),
            EPT_FLOATMATRIX3D => PropertyValue::FloatMatrix3D(r.read_mat3_f32()?),
            EPT_FLAGS => PropertyValue::Flags(r.read_u32()?),
            EPT_MODELINSTANCE => {
                return Err(r.err_at(
                    entry_pos,
                    format!(
                        "unsupported SKA property type EPT_MODELINSTANCE (26) for prop_id={id}"
                    ),
                ));
            }
            other => {
                return Err(r.err_at(
                    entry_pos,
                    format!("unknown entity property type {other} for prop_id={id} (id_and_type=0x{id_and_type:08X})"),
                ));
            }
        };
        props.push(EntityProperty {
            id,
            prop_type,
            value,
        });
    }
    Ok(props)
}

impl WldFile {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);

        // 1. Optional BUIV header
        let build_major = if r.peek_tag() == Some(*b"BUIV") {
            r.expect_tag(*b"BUIV")?;
            Some(r.read_i32()?)
        } else {
            None
        };

        // 2. WRLD tag
        r.expect_tag(*b"WRLD")?;

        // 3. Optional WLIF (brush section copy, outside dictionary mode)
        let brush_world_info = if r.peek_tag() == Some(*b"WLIF") {
            Some(read_world_info(&mut r, false, None)?)
        } else {
            None
        };

        // 4. Brush dictionary begin
        let brush_dict = DictScope::begin(&mut r)?;
        let brush_payload_start = r.pos();

        // 5. Brush archive (BRAR ... EOAR)
        r.expect_tag(*b"BRAR")?;
        let bc_pos = r.pos();
        let brush_count = r.read_i32()?;
        if brush_count < 0 {
            return Err(r.err_at(bc_pos, format!("negative BRAR brush_count: {brush_count}")));
        }
        let mut brushes = Vec::with_capacity(brush_count as usize);
        for i in 0..brush_count {
            brushes.push(
                read_brush(&mut r, &brush_dict)
                    .map_err(|e| e.with_context(format!("brush[{i}]")))?,
            );
        }
        let portal_sector_links = if r.peek_tag() == Some(*b"PSLS") {
            read_portal_sector_links(&mut r)?
        } else {
            Vec::new()
        };
        r.expect_tag(*b"EOAR")?;

        // 6. Optional Terrain archive (TRAR ... EOTA)
        let terrain_count = if r.peek_tag() == Some(*b"TRAR") {
            r.expect_tag(*b"TRAR")?;
            let tc_pos = r.pos();
            let tc = r.read_i32()?;
            if tc < 0 {
                return Err(r.err_at(tc_pos, format!("negative TRAR terrain_count: {tc}")));
            }
            if tc > 0 {
                return Err(r.err_at(
                    tc_pos,
                    format!("non-empty TRAR terrain archive (terrain_count={tc}) not specified in WLD-FORMAT.md"),
                ));
            }
            r.expect_tag(*b"EOTA")?;
            tc
        } else {
            0
        };

        // 7. Brush dictionary end
        let brush_payload_end = r.pos();
        let raw_brush_payload = data[brush_payload_start..brush_payload_end].to_vec();
        let has_brush_dict = brush_dict.enabled;
        let brush_dict_entries = brush_dict.entries.clone();
        brush_dict.end(&mut r)?;

        // 8. State dictionary begin
        let state_dict = DictScope::begin(&mut r)?;
        let has_state_dict = state_dict.enabled;
        let state_dict_entries = state_dict.entries.clone();

        // 9. World state (WSTA)
        r.expect_tag(*b"WSTA")?;
        let sv_pos = r.pos();
        let state_version = r.read_i32()?;
        if state_version != 9 {
            return Err(r.err_at(
                sv_pos,
                format!("unsupported WSTA state_version: {state_version} (expected 9)"),
            ));
        }

        let world_info = read_world_info(&mut r, true, Some(&state_dict))?;
        let background_color = r.read_u32()?;

        let (has_nfid, next_entity_id) = if r.peek_tag() == Some(*b"NFID") {
            r.expect_tag(*b"NFID")?;
            (true, r.read_u32()?)
        } else {
            (false, 1)
        };

        r.expect_tag(*b"BGVW")?;
        let bg_viewer_id = r.read_i32()?;

        r.expect_tag(*b"BRDP")?;
        let up_file = r.read_string()?;
        let front_file = r.read_string()?;
        let right_file = r.read_string()?;
        let mut params = [0.0f32; 12];
        for p in &mut params {
            *p = r.read_f32()?;
        }
        let backdrop = BackdropParams {
            up_file,
            front_file,
            right_file,
            params,
        };

        r.expect_tag(*b"BDRO")?;
        let backdrop_object = r.read_string()?;

        r.expect_tag(*b"VWPS")?;
        let view_focus = r.read_placement()?;
        let view_target_dist = r.read_f32()?;

        let thumb_focus = if r.peek_tag() == Some(*b"TBPS") {
            r.expect_tag(*b"TBPS")?;
            Some((r.read_placement()?, r.read_f32()?))
        } else {
            None
        };

        // Pass 1: Entity header table (ENs2 / ENTs)
        let ent_tag_pos = r.pos();
        let ent_tag = r.read_tag()?;
        let entity_by_id = if ent_tag == *b"ENs2" {
            true
        } else if ent_tag == *b"ENTs" {
            false
        } else {
            return Err(r.err_at(
                ent_tag_pos,
                format!("expected 'ENs2' or 'ENTs', got {}", format_tag(ent_tag)),
            ));
        };

        let ec_pos = r.pos();
        let entity_count = r.read_i32()?;
        if entity_count < 0 {
            return Err(r.err_at(ec_pos, format!("negative entity_count: {entity_count}")));
        }

        let mut headers = Vec::with_capacity(entity_count as usize);
        for i in 0..entity_count {
            let entity_id = if entity_by_id {
                r.read_u32()?
            } else {
                i as u32
            };
            let class_file = state_dict.read_filename(&mut r)?;
            let placement = r.read_placement()?;
            headers.push((entity_id, class_file, placement));
        }

        // Pass 2: Entity bodies (ENT4)
        let mut entities = Vec::with_capacity(entity_count as usize);
        for (idx, (entity_id, class_file, placement)) in headers.into_iter().enumerate() {
            let body_tag_pos = r.pos();
            let body_tag = r.peek_tag();
            if body_tag != Some(*b"ENT4") {
                let got = body_tag.map(format_tag).unwrap_or_else(|| "EOF".into());
                return Err(r.err_at(
                    body_tag_pos,
                    format!(
                        "entity[{idx}] (id={entity_id}, class={class_file}): expected 'ENT4', got {got}"
                    ),
                ));
            }
            r.expect_tag(*b"ENT4")?;
            let body_id = r.read_u32()?;
            if body_id != entity_id {
                return Err(r.err_at(
                    body_tag_pos,
                    format!("ENT4 entity_id mismatch: header={entity_id}, body={body_id}"),
                ));
            }
            let ds_pos = r.pos();
            let data_size = r.read_i32()?;
            if data_size < 0 {
                return Err(r.err_at(ds_pos, format!("negative ENT4 data_size: {data_size}")));
            }
            let body_start = r.pos();
            let body_end = body_start
                .checked_add(data_size as usize)
                .ok_or_else(|| r.err_at(ds_pos, "ENT4 data_size overflow"))?;
            if body_end > r.len() {
                return Err(r.err_at(
                    ds_pos,
                    format!(
                        "ENT4 data_size {data_size} exceeds EOF (body_end={body_end}, len={})",
                        r.len()
                    ),
                ));
            }

            let ctx = format!("entity[{idx}] id={entity_id} {class_file}");
            let render_type = r.read_u32()?;
            let physics_flags = r.read_u32()?;
            let collision_flags = r.read_u32()?;
            let spawn_flags = r.read_u32()?;
            let flags = r.read_u32()?;
            let rotation = r.read_mat3_f32()?;

            let mut brush_index = None;
            let mut terrain_index = None;
            let mut model = None;
            match render_type {
                RT_ILLEGAL | RT_NONE | RT_VOID => {}
                RT_BRUSH | RT_FIELDBRUSH => {
                    brush_index = Some(r.read_i32()?);
                }
                RT_TERRAIN => {
                    terrain_index = Some(r.read_i32()?);
                }
                RT_MODEL | RT_EDITORMODEL => {
                    model = Some(
                        read_model_object(&mut r, &state_dict)
                            .map_err(|e| e.with_context(ctx.clone()))?,
                    );
                }
                RT_SKAMODEL | RT_SKAEDITORMODEL => {
                    return Err(r
                        .err(format!("unsupported SKA render_type={render_type}"))
                        .with_context(ctx));
                }
                other => {
                    return Err(r
                        .err(format!("unknown render_type={other}"))
                        .with_context(ctx));
                }
            }

            let parent = if r.peek_tag() == Some(*b"PART") {
                r.expect_tag(*b"PART")?;
                let parent_id = r.read_i32()?;
                let rel = r.read_placement()?;
                Some((parent_id, rel))
            } else {
                None
            };

            let properties =
                read_properties(&mut r, &state_dict).map_err(|e| e.with_context(ctx.clone()))?;

            let mut has_ligh = false;
            let mut light_layers = Vec::new();
            if r.peek_tag() == Some(*b"LIGH") {
                has_ligh = true;
                r.expect_tag(*b"LIGH")?;
                let lc_pos = r.pos();
                let layer_count = r.read_i32()?;
                if layer_count < 0 {
                    return Err(r
                        .err_at(lc_pos, format!("negative LIGH layer_count: {layer_count}"))
                        .with_context(ctx));
                }
                light_layers.reserve(layer_count as usize);
                for _ in 0..layer_count {
                    light_layers.push([
                        r.read_i32()?,
                        r.read_i32()?,
                        r.read_i32()?,
                        r.read_i32()?,
                        r.read_i32()?,
                    ]);
                }
            }

            if r.pos() > body_end {
                return Err(r
                    .err(format!(
                        "ENT4 body overran data_size: pos={}, body_end={body_end}",
                        r.pos()
                    ))
                    .with_context(ctx));
            }
            let trailer_bytes_skipped = body_end - r.pos();
            let trailer_bytes = r.read_bytes(trailer_bytes_skipped)?.to_vec();

            entities.push(EntityInstance {
                entity_id,
                class_file,
                placement,
                render_type,
                physics_flags,
                collision_flags,
                spawn_flags,
                flags,
                rotation,
                brush_index,
                terrain_index,
                model,
                parent,
                properties,
                has_ligh,
                light_layers,
                trailer_bytes,
                trailer_bytes_skipped,
            });
        }

        // ENOR
        let (has_enor, entity_order) = if r.peek_tag() == Some(*b"ENOR") {
            r.expect_tag(*b"ENOR")?;
            let oc_pos = r.pos();
            let order_count = r.read_i32()?;
            if order_count < 0 {
                return Err(r.err_at(oc_pos, format!("negative ENOR count: {order_count}")));
            }
            let mut order = Vec::with_capacity(order_count as usize);
            for _ in 0..order_count {
                order.push(r.read_u32()?);
            }
            (true, order)
        } else {
            (false, Vec::new())
        };

        // ESL2 ... ESLE
        let (has_esl2, entity_sector_links) = if r.peek_tag() == Some(*b"ESL2") {
            (true, read_entity_sector_links(&mut r)?)
        } else {
            (false, Vec::new())
        };

        // 10. State dictionary end
        state_dict.end(&mut r)?;

        // 11. WEND
        r.expect_tag(*b"WEND")?;

        if !r.is_eof() {
            return Err(r.err(format!(
                "trailing bytes after WEND: {} bytes remaining",
                r.remaining()
            )));
        }

        Ok(WldFile {
            build_major,
            brush_world_info,
            has_brush_dict,
            brush_dict_entries,
            raw_brush_payload,
            brushes,
            portal_sector_links,
            terrain_count,
            has_state_dict,
            state_dict_entries,
            state_version,
            world_info,
            background_color,
            has_nfid,
            next_entity_id,
            bg_viewer_id,
            backdrop,
            backdrop_object,
            view_focus,
            view_target_dist,
            thumb_focus,
            entity_by_id,
            entities,
            has_enor,
            entity_order,
            has_esl2,
            entity_sector_links,
        })
    }

    /// Encodes this world back into Serious Engine 1 `.wld` binary format.
    pub fn encode(&self) -> Result<Vec<u8>> {
        encode_wld(self)
    }

    pub fn stats(&self) -> WldStats {
        let mut s = WldStats {
            brushes: self.brushes.len(),
            entities: self.entities.len(),
            ..Default::default()
        };
        for b in &self.brushes {
            s.mips += b.mips.len();
            for m in &b.mips {
                s.sectors += m.sectors.len();
                for sec in &m.sectors {
                    s.polygons += sec.polygons.len();
                    for p in &sec.polygons {
                        if (p.flags & BPOF_PORTAL) != 0 {
                            s.portals += 1;
                        }
                    }
                }
            }
        }
        s
    }

    /// Exports brush geometry (mip 0 per brush) as a Wavefront OBJ string in world space.
    /// Filters out `BPOF_INVISIBLE` and `BPOF_PORTAL` polygons so solid geometry is cleanly viewable.
    pub fn export_brushes_obj(&self) -> String {
        let mut owner_by_brush: BTreeMap<usize, &EntityInstance> = BTreeMap::new();
        for ent in &self.entities {
            if (ent.render_type == RT_BRUSH || ent.render_type == RT_FIELDBRUSH)
                && (ent.flags & ENF_DELETED) == 0
            {
                if let Some(bi) = ent.brush_index {
                    if bi >= 0 {
                        owner_by_brush.entry(bi as usize).or_insert(ent);
                    }
                }
            }
        }

        let mut out = String::new();
        let _ = writeln!(out, "# Exported by se1-import wld::export_brushes_obj");
        let _ = writeln!(out, "# World: {}", self.world_info.world_name);
        let mut next_v: usize = 1;

        for (bi, brush) in self.brushes.iter().enumerate() {
            let Some(mip) = brush.mips.first() else {
                continue;
            };
            let (pos, rot, owner_label) = if let Some(ent) = owner_by_brush.get(&bi) {
                (
                    ent.placement.position,
                    ent.rotation,
                    format!("brush_{bi}_entity_{}", ent.entity_id),
                )
            } else {
                (
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                    format!("brush_{bi}"),
                )
            };

            let mut obj_header_written = false;
            for sec in &mip.sectors {
                if (sec.flags & BSCF_INVISIBLE) != 0 {
                    continue;
                }
                let base_v = next_v;
                let mut has_emitted_poly = false;
                let mut sec_header_pending = Vec::new();

                for poly in &sec.polygons {
                    if (poly.flags & (BPOF_INVISIBLE | BPOF_PORTAL)) != 0 {
                        continue;
                    }
                    let tris = triangulate_polygon(sec, poly);
                    if tris.is_empty() {
                        continue;
                    }
                    has_emitted_poly = true;
                    sec_header_pending.push(tris);
                }

                if !has_emitted_poly {
                    continue;
                }
                if !obj_header_written {
                    let _ = writeln!(out, "o {owner_label}");
                    obj_header_written = true;
                }

                for v in &sec.vertices {
                    let w = transform_point(v, rot, pos);
                    let _ = writeln!(out, "v {:.6} {:.6} {:.6}", w[0], w[1], w[2]);
                    next_v += 1;
                }

                for tris in sec_header_pending {
                    for [a, b, c] in tris {
                        if a < sec.vertices.len()
                            && b < sec.vertices.len()
                            && c < sec.vertices.len()
                            && a != b
                            && b != c
                            && a != c
                        {
                            let _ = writeln!(out, "f {} {} {}", base_v + a, base_v + b, base_v + c);
                        }
                    }
                }
            }
        }
        out
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WldStats {
    pub brushes: usize,
    pub mips: usize,
    pub sectors: usize,
    pub polygons: usize,
    pub portals: usize,
    pub entities: usize,
}

fn transform_point(v_rel: &[f64; 3], m: [f32; 9], pos: [f32; 3]) -> [f64; 3] {
    let x = v_rel[0];
    let y = v_rel[1];
    let z = v_rel[2];
    [
        (m[0] as f64) * x + (m[1] as f64) * y + (m[2] as f64) * z + (pos[0] as f64),
        (m[3] as f64) * x + (m[4] as f64) * y + (m[5] as f64) * z + (pos[1] as f64),
        (m[6] as f64) * x + (m[7] as f64) * y + (m[8] as f64) * z + (pos[2] as f64),
    ]
}

fn triangulate_polygon(sec: &BrushSector, poly: &BrushPolygon) -> Vec<[usize; 3]> {
    let mut tris = Vec::new();
    if (poly.flags & BPOF_INVALIDTRIANGLES) == 0
        && poly.tri_elems.len() >= 3
        && poly.tri_elems.len().is_multiple_of(3)
    {
        for chunk in poly.tri_elems.as_chunks::<3>().0 {
            let i0 = chunk[0];
            let i1 = chunk[1];
            let i2 = chunk[2];
            if i0 < 0 || i1 < 0 || i2 < 0 {
                continue;
            }
            let Some(&v0) = poly.tri_verts.get(i0 as usize) else {
                continue;
            };
            let Some(&v1) = poly.tri_verts.get(i1 as usize) else {
                continue;
            };
            let Some(&v2) = poly.tri_verts.get(i2 as usize) else {
                continue;
            };
            if v0 >= 0 && v1 >= 0 && v2 >= 0 {
                tris.push([v0 as usize, v1 as usize, v2 as usize]);
            }
        }
        if !tris.is_empty() {
            return tris;
        }
    }

    // Fallback: ordered edge loop fan triangulation
    let mut loop_verts = Vec::new();
    for &raw_edge in &poly.poly_edges {
        let edge_idx = (raw_edge & 0x7FFF_FFFF) as usize;
        let reverse = (raw_edge & 0x8000_0000) != 0;
        let Some(edge) = sec.edges.get(edge_idx) else {
            continue;
        };
        let v_start = if reverse { edge[1] } else { edge[0] };
        let v_end = if reverse { edge[0] } else { edge[1] };
        if v_start < 0 || v_end < 0 {
            continue;
        }
        if let (Some(&first), Some(&last)) = (loop_verts.first(), loop_verts.last()) {
            if first == v_start as usize && loop_verts.len() >= 3 {
                break;
            } else if last != v_start as usize {
                loop_verts.push(v_start as usize);
            }
        } else {
            loop_verts.push(v_start as usize);
        }
        loop_verts.push(v_end as usize);
    }
    if loop_verts.len() >= 2 && loop_verts.first() == loop_verts.last() {
        loop_verts.pop();
    }
    if loop_verts.len() >= 3 {
        let v0 = loop_verts[0];
        for i in 1..(loop_verts.len() - 1) {
            tris.push([v0, loop_verts[i], loop_verts[i + 1]]);
        }
    }
    tris
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as i32).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    fn push_dfnm(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(b"DFNM");
        push_str(buf, s);
    }

    fn push_placement(buf: &mut Vec<u8>, pos: [f32; 3], ang: [f32; 3]) {
        for v in pos.into_iter().chain(ang) {
            buf.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn push_dict(buf: &mut Vec<u8>, entries: &[&str]) -> usize {
        let offset = buf.len();
        buf.extend_from_slice(b"DICT");
        buf.extend_from_slice(&(entries.len() as i32).to_le_bytes());
        for e in entries {
            push_dfnm(buf, e);
        }
        buf.extend_from_slice(b"DEND");
        offset
    }

    #[test]
    fn parses_dictionary_scope() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"DPOS");
        let off_patch = buf.len();
        buf.extend_from_slice(&0i32.to_le_bytes());
        // payload: two dict indices
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());
        let dict_off = push_dict(&mut buf, &["Textures\\A.tex", "Classes\\WorldBase.ecl"]);
        buf[off_patch..off_patch + 4].copy_from_slice(&(dict_off as i32).to_le_bytes());

        let mut r = Reader::new(&buf);
        let scope = DictScope::begin(&mut r).unwrap();
        assert_eq!(
            scope.read_filename(&mut r).unwrap(),
            "Classes\\WorldBase.ecl"
        );
        assert_eq!(scope.read_filename(&mut r).unwrap(), "Textures\\A.tex");
        scope.end(&mut r).unwrap();
        assert!(r.is_eof());
    }

    #[test]
    fn parses_properties_including_placement3d() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"PRPS");
        buf.extend_from_slice(&3i32.to_le_bytes());

        // Prop 1: id=10, EPT_FLOAT (3)
        buf.extend_from_slice(&((10u32 << 8) | EPT_FLOAT as u32).to_le_bytes());
        buf.extend_from_slice(&42.5f32.to_le_bytes());

        // Prop 2: id=20, EPT_PLACEMENT3D (18)
        buf.extend_from_slice(&((20u32 << 8) | EPT_PLACEMENT3D as u32).to_le_bytes());
        push_placement(&mut buf, [1.0, 2.0, 3.0], [90.0, 0.0, 0.0]);

        // Prop 3: id=30, EPT_STRINGTRANS (22)
        buf.extend_from_slice(&((30u32 << 8) | EPT_STRINGTRANS as u32).to_le_bytes());
        buf.extend_from_slice(b"DTRS");
        push_str(&mut buf, "Hello");

        let mut r = Reader::new(&buf);
        let dict = DictScope {
            enabled: false,
            entries: Vec::new(),
            dict_end_pos: None,
        };
        let props = read_properties(&mut r, &dict).unwrap();
        assert_eq!(props.len(), 3);
        assert_eq!(props[0].id, 10);
        assert_eq!(props[0].value, PropertyValue::Float(42.5));
        assert_eq!(props[1].id, 20);
        assert_eq!(
            props[1].value,
            PropertyValue::Placement3D(Placement3D {
                position: [1.0, 2.0, 3.0],
                angles: [90.0, 0.0, 0.0],
            })
        );
        assert_eq!(props[2].id, 30);
        assert_eq!(props[2].value, PropertyValue::StringTrans("Hello".into()));
        assert!(r.is_eof());
    }

    #[test]
    fn parses_wlif_with_ssm3_outside_and_inside_dict() {
        // Outside dictionary mode: thumbnail is raw DFNM
        let mut raw = Vec::new();
        raw.extend_from_slice(b"WLIF");
        raw.extend_from_slice(b"DTRS");
        push_str(&mut raw, "CityMap");
        raw.extend_from_slice(&7u32.to_le_bytes());
        push_str(&mut raw, "City desc");
        raw.extend_from_slice(b"SSM3");
        raw.extend_from_slice(&1i32.to_le_bytes());
        push_str(&mut raw, "Hunt");
        raw.extend_from_slice(&1i32.to_le_bytes()); // faction
        raw.extend_from_slice(&2i32.to_le_bytes()); // order
        push_str(&mut raw, "Brief");
        push_str(&mut raw, "Obj");
        push_dfnm(&mut raw, "Textures\\Thumb.tex");

        let mut r = Reader::new(&raw);
        let wi = read_world_info(&mut r, false, None).unwrap();
        assert_eq!(wi.world_name, "CityMap");
        assert_eq!(wi.spawn_flags, 7);
        assert_eq!(wi.missions.len(), 1);
        assert_eq!(wi.missions[0].title, "Hunt");
        assert_eq!(wi.missions[0].faction, 1);
        assert_eq!(wi.missions[0].mission_order, 2);
        assert_eq!(wi.missions[0].briefing, "Brief");
        assert_eq!(wi.missions[0].objective, "Obj");
        assert_eq!(wi.missions[0].thumbnail, "Textures\\Thumb.tex");
        assert!(r.is_eof());

        // Inside dictionary mode: thumbnail is i32 index
        let mut d = Vec::new();
        d.extend_from_slice(b"WLIF");
        push_str(&mut d, "CityMap");
        d.extend_from_slice(&7u32.to_le_bytes());
        push_str(&mut d, "City desc");
        d.extend_from_slice(b"SSM3");
        d.extend_from_slice(&1i32.to_le_bytes());
        push_str(&mut d, "Survive");
        d.extend_from_slice(&0i32.to_le_bytes()); // faction
        d.extend_from_slice(&(-1i32).to_le_bytes()); // order
        push_str(&mut d, "Brief2");
        push_str(&mut d, "Obj2");
        d.extend_from_slice(&0i32.to_le_bytes()); // dict idx 0

        let dict = DictScope {
            enabled: true,
            entries: vec!["Textures\\DinoThumb.tex".into()],
            dict_end_pos: None,
        };
        let mut r2 = Reader::new(&d);
        let wi2 = read_world_info(&mut r2, true, Some(&dict)).unwrap();
        assert_eq!(wi2.missions.len(), 1);
        assert_eq!(wi2.missions[0].title, "Survive");
        assert_eq!(wi2.missions[0].faction, 0);
        assert_eq!(wi2.missions[0].mission_order, -1);
        assert_eq!(wi2.missions[0].thumbnail, "Textures\\DinoThumb.tex");
        assert!(r2.is_eof());
    }

    #[test]
    fn parses_minimal_wld_with_brush_polygon_portal_and_entity() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"BUIV");
        buf.extend_from_slice(&10000i32.to_le_bytes());
        buf.extend_from_slice(b"WRLD");

        // Brush WLIF
        buf.extend_from_slice(b"WLIF");
        buf.extend_from_slice(b"DTRS");
        push_str(&mut buf, "TestWorld");
        buf.extend_from_slice(&0u32.to_le_bytes());
        push_str(&mut buf, "Desc");

        // Brush DPOS
        buf.extend_from_slice(b"DPOS");
        let bdict_patch = buf.len();
        buf.extend_from_slice(&0i32.to_le_bytes());

        // BRAR
        buf.extend_from_slice(b"BRAR");
        buf.extend_from_slice(&1i32.to_le_bytes()); // 1 brush
        buf.extend_from_slice(b"BR3D");
        buf.extend_from_slice(&14i32.to_le_bytes()); // version 14
        buf.extend_from_slice(&1i32.to_le_bytes()); // 1 mip
        buf.extend_from_slice(b"BRMP");
        buf.extend_from_slice(&1000.0f32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes()); // 1 sector
        buf.extend_from_slice(b"BSC ");
        buf.extend_from_slice(&3i32.to_le_bytes());
        push_str(&mut buf, "Sec0");
        buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes()); // color
        buf.extend_from_slice(&0x808080FFu32.to_le_bytes()); // ambient
        buf.extend_from_slice(&0u32.to_le_bytes()); // flags
        buf.extend_from_slice(&0u32.to_le_bytes()); // flags2
        buf.extend_from_slice(&0u32.to_le_bytes()); // vis_flags

        // 3 vertices
        buf.extend_from_slice(b"VTXs");
        buf.extend_from_slice(&3i32.to_le_bytes());
        for v in [[0.0f64, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in v {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }
        // 1 plane
        buf.extend_from_slice(b"PLNs");
        buf.extend_from_slice(&1i32.to_le_bytes());
        for c in [0.0f64, 0.0, 1.0, 0.0] {
            buf.extend_from_slice(&c.to_le_bytes());
        }
        // 3 edges
        buf.extend_from_slice(b"EDGs");
        buf.extend_from_slice(&3i32.to_le_bytes());
        for e in [[0i32, 1], [1, 2], [2, 0]] {
            buf.extend_from_slice(&e[0].to_le_bytes());
            buf.extend_from_slice(&e[1].to_le_bytes());
        }
        // 2 polygons (1 solid, 1 portal)
        buf.extend_from_slice(b"BPOs");
        buf.extend_from_slice(&4i32.to_le_bytes()); // BPOV_TRIANGLES
        buf.extend_from_slice(&2i32.to_le_bytes());
        for pflags in [0u32, BPOF_PORTAL] {
            buf.extend_from_slice(&0i32.to_le_bytes()); // plane_index
            buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes()); // color
            buf.extend_from_slice(&pflags.to_le_bytes());
            for _ in 0..3 {
                buf.extend_from_slice(&0i32.to_le_bytes()); // dict idx 0
                for _ in 0..6 {
                    buf.extend_from_slice(&0.0f32.to_le_bytes());
                }
                buf.extend_from_slice(&[0u8; 4]);
                buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes());
            }
            buf.extend_from_slice(&[0u8; 8]); // properties
            buf.extend_from_slice(&3i32.to_le_bytes()); // 3 poly_edges
            for e in [0u32, 1, 2] {
                buf.extend_from_slice(&e.to_le_bytes());
            }
            buf.extend_from_slice(&3i32.to_le_bytes()); // tri_verts
            for v in [0i32, 1, 2] {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            buf.extend_from_slice(&3i32.to_le_bytes()); // tri_elems
            for ti in [0i32, 1, 2] {
                buf.extend_from_slice(&ti.to_le_bytes());
            }
            buf.extend_from_slice(b"LSHM");
            buf.extend_from_slice(&[0u8; 24]); // 6 * 4 bytes
            buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes()); // shadow_color
        }
        buf.extend_from_slice(b"BREN");
        buf.extend_from_slice(b"EOAR");

        let bdict_off = push_dict(&mut buf, &["Textures\\Wall.tex"]);
        buf[bdict_patch..bdict_patch + 4].copy_from_slice(&(bdict_off as i32).to_le_bytes());

        // State DPOS
        buf.extend_from_slice(b"DPOS");
        let sdict_patch = buf.len();
        buf.extend_from_slice(&0i32.to_le_bytes());

        buf.extend_from_slice(b"WSTA");
        buf.extend_from_slice(&9i32.to_le_bytes());
        buf.extend_from_slice(b"WLIF");
        push_str(&mut buf, "TestWorld");
        buf.extend_from_slice(&0u32.to_le_bytes());
        push_str(&mut buf, "Desc");
        buf.extend_from_slice(&0x000000FFu32.to_le_bytes()); // bg color
        buf.extend_from_slice(b"NFID");
        buf.extend_from_slice(&2u32.to_le_bytes());
        buf.extend_from_slice(b"BGVW");
        buf.extend_from_slice(&(-1i32).to_le_bytes());
        buf.extend_from_slice(b"BRDP");
        push_str(&mut buf, "");
        push_str(&mut buf, "");
        push_str(&mut buf, "");
        for _ in 0..12 {
            buf.extend_from_slice(&0.0f32.to_le_bytes());
        }
        buf.extend_from_slice(b"BDRO");
        push_str(&mut buf, "");
        buf.extend_from_slice(b"VWPS");
        push_placement(&mut buf, [0.0; 3], [0.0; 3]);
        buf.extend_from_slice(&10.0f32.to_le_bytes());

        // ENs2 header (1 brush entity)
        buf.extend_from_slice(b"ENs2");
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes()); // entity_id
        buf.extend_from_slice(&0i32.to_le_bytes()); // class dict idx
        push_placement(&mut buf, [10.0, 0.0, 0.0], [0.0; 3]);

        // ENT4 body
        buf.extend_from_slice(b"ENT4");
        buf.extend_from_slice(&1u32.to_le_bytes());
        let ds_patch = buf.len();
        buf.extend_from_slice(&0i32.to_le_bytes());
        let body_start = buf.len();
        buf.extend_from_slice(&RT_BRUSH.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // physics
        buf.extend_from_slice(&0u32.to_le_bytes()); // collision
        buf.extend_from_slice(&0u32.to_le_bytes()); // spawn
        buf.extend_from_slice(&ENF_ZONING.to_le_bytes()); // flags
        for v in [1.0f32, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf.extend_from_slice(&0i32.to_le_bytes()); // brush_index
        buf.extend_from_slice(b"PRPS");
        buf.extend_from_slice(&0i32.to_le_bytes());
        // 4-byte unknown subclass trailer
        buf.extend_from_slice(&0xDEADBEEFu32.to_le_bytes());
        let body_size = (buf.len() - body_start) as i32;
        buf[ds_patch..ds_patch + 4].copy_from_slice(&body_size.to_le_bytes());

        buf.extend_from_slice(b"ENOR");
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());

        let sdict_off = push_dict(&mut buf, &["Classes\\WorldBase.ecl"]);
        buf[sdict_patch..sdict_patch + 4].copy_from_slice(&(sdict_off as i32).to_le_bytes());

        buf.extend_from_slice(b"WEND");

        let wld = WldFile::parse(&buf).unwrap();
        let st = wld.stats();
        assert_eq!(st.brushes, 1);
        assert_eq!(st.mips, 1);
        assert_eq!(st.sectors, 1);
        assert_eq!(st.polygons, 2);
        assert_eq!(st.portals, 1);
        assert_eq!(st.entities, 1);
        assert_eq!(wld.entities[0].trailer_bytes_skipped, 4);

        let obj = wld.export_brushes_obj();
        assert!(obj.contains("v 10.000000 0.000000 0.000000"));
        assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 1);
    }

    #[test]
    fn rejects_empty_and_truncated_header() {
        assert!(WldFile::parse(&[]).is_err());
        assert!(WldFile::parse(b"BUIV").is_err());
        assert!(WldFile::parse(b"NOPE\x10\x27\x00\x00").is_err());
    }

    #[test]
    fn rejects_invalid_buiv_and_missing_wlif() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"BUIV");
        buf.extend_from_slice(&9999i32.to_le_bytes());
        assert!(WldFile::parse(&buf).is_err());

        let mut buf2 = Vec::new();
        buf2.extend_from_slice(b"BUIV");
        buf2.extend_from_slice(&10000i32.to_le_bytes());
        buf2.extend_from_slice(b"XXXX");
        buf2.extend_from_slice(&0i32.to_le_bytes());
        assert!(WldFile::parse(&buf2).is_err());
    }

    #[test]
    fn rejects_out_of_bounds_dict_scope() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"DPOS");
        buf.extend_from_slice(&9999i32.to_le_bytes()); // out of bounds offset
        let mut r = Reader::new(&buf);
        assert!(DictScope::begin(&mut r).is_err());

        let mut trunc = Vec::new();
        trunc.extend_from_slice(b"DPOS");
        trunc.extend_from_slice(&8i32.to_le_bytes());
        trunc.extend_from_slice(b"DICT");
        // missing count
        let mut r2 = Reader::new(&trunc);
        assert!(DictScope::begin(&mut r2).is_err());
    }

    #[test]
    fn rejects_truncated_world_and_huge_counts() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"BUIV");
        buf.extend_from_slice(&10000i32.to_le_bytes());
        buf.extend_from_slice(b"WLD ");
        buf.extend_from_slice(&i32::MAX.to_le_bytes());
        assert!(WldFile::parse(&buf).is_err());

        let mut neg = Vec::new();
        neg.extend_from_slice(b"BUIV");
        neg.extend_from_slice(&10000i32.to_le_bytes());
        neg.extend_from_slice(b"WLIF");
        neg.extend_from_slice(&(-1i32).to_le_bytes());
        assert!(WldFile::parse(&neg).is_err());
    }

    #[test]
    fn triangulate_polygon_handles_bad_and_degenerate_edges() {
        let sec = BrushSector {
            version: 0,
            name: String::new(),
            color: 0,
            ambient: 0,
            flags: 0,
            flags2: 0,
            vis_flags: 0,
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0]],
            planes: Vec::new(),
            edges: vec![[0, 1], [-1, 0], [0, -1]],
            polygons: Vec::new(),
            bsp_nodes: Vec::new(),
        };
        // Out-of-range edge indices, negative vertex indices, and < 3 vertex loops
        let poly = BrushPolygon {
            plane_index: 0,
            color: 0,
            flags: 0,
            textures: [
                BrushTextureLayer::default(),
                BrushTextureLayer::default(),
                BrushTextureLayer::default(),
            ],
            properties: BrushPolygonProperties::default(),
            poly_edges: vec![99, 1, 2, 0],
            tri_verts: Vec::new(),
            tri_elems: Vec::new(),
            shadow_map: ShadowMapMeta {
                tag: [0; 4],
                flags: 0,
                first_mip_level: 0,
                mex_offset_x: 0,
                mex_offset_y: 0,
                mex_width: 0,
                mex_height: 0,
                layer_chunk: None,
                poly_size_u: 0,
                poly_size_v: 0,
                layers: Vec::new(),
            },
            shadow_color: 0,
        };
        assert!(triangulate_polygon(&sec, &poly).is_empty());
    }
}
