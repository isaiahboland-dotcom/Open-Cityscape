use crate::{format_tag, AaBBox3f, Placement3D, Plane3f, Reader, Result};

pub use crate::wld_brush::*;
pub use crate::wld_encode::encode_wld;
pub use crate::wld_json::{
    apply_wld_json_patch, export_wld_to_json, patch_wld_bytes_from_json, WldPatchSummary,
};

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
    pub brushes: Vec<Brush>,
    pub has_psls: bool,
    pub portal_sector_links: Vec<SectorLink>,
    pub has_trar: bool,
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
    pub trailer: EntityTrailer,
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
pub struct SoundObjectParams {
    pub dropped_out: i32,
    pub flags: i32,
    pub left_vol: f32,
    pub right_vol: f32,
    pub left_filter: i32,
    pub right_filter: i32,
    pub pitch_shift: f32,
    pub phase_shift: f32,
    pub delay: f32,
    pub delayed: f32,
    pub last_left_vol: f32,
    pub last_right_vol: f32,
    pub last_left_sample: i16,
    pub last_right_sample: i16,
    pub left_offset: f32,
    pub right_offset: f32,
    pub offset_delta: f32,
    pub falloff: f32,
    pub hotspot: f32,
    pub max_vol: f32,
    pub pitch: f32,
}

impl SoundObjectParams {
    pub fn from_bytes(bytes: &[u8; 80]) -> Self {
        let i32_at = |off: usize| i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        let i16_at = |off: usize| i16::from_le_bytes(bytes[off..off + 2].try_into().unwrap());
        let f32_at = |off: usize| f32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        Self {
            dropped_out: i32_at(0),
            flags: i32_at(4),
            left_vol: f32_at(8),
            right_vol: f32_at(12),
            left_filter: i32_at(16),
            right_filter: i32_at(20),
            pitch_shift: f32_at(24),
            phase_shift: f32_at(28),
            delay: f32_at(32),
            delayed: f32_at(36),
            last_left_vol: f32_at(40),
            last_right_vol: f32_at(44),
            last_left_sample: i16_at(48),
            last_right_sample: i16_at(50),
            left_offset: f32_at(52),
            right_offset: f32_at(56),
            offset_delta: f32_at(60),
            falloff: f32_at(64),
            hotspot: f32_at(68),
            max_vol: f32_at(72),
            pitch: f32_at(76),
        }
    }

    pub fn to_bytes(&self) -> [u8; 80] {
        let mut out = [0u8; 80];
        out[0..4].copy_from_slice(&self.dropped_out.to_le_bytes());
        out[4..8].copy_from_slice(&self.flags.to_le_bytes());
        out[8..12].copy_from_slice(&self.left_vol.to_le_bytes());
        out[12..16].copy_from_slice(&self.right_vol.to_le_bytes());
        out[16..20].copy_from_slice(&self.left_filter.to_le_bytes());
        out[20..24].copy_from_slice(&self.right_filter.to_le_bytes());
        out[24..28].copy_from_slice(&self.pitch_shift.to_le_bytes());
        out[28..32].copy_from_slice(&self.phase_shift.to_le_bytes());
        out[32..36].copy_from_slice(&self.delay.to_le_bytes());
        out[36..40].copy_from_slice(&self.delayed.to_le_bytes());
        out[40..44].copy_from_slice(&self.last_left_vol.to_le_bytes());
        out[44..48].copy_from_slice(&self.last_right_vol.to_le_bytes());
        out[48..50].copy_from_slice(&self.last_left_sample.to_le_bytes());
        out[50..52].copy_from_slice(&self.last_right_sample.to_le_bytes());
        out[52..56].copy_from_slice(&self.left_offset.to_le_bytes());
        out[56..60].copy_from_slice(&self.right_offset.to_le_bytes());
        out[60..64].copy_from_slice(&self.offset_delta.to_le_bytes());
        out[64..68].copy_from_slice(&self.falloff.to_le_bytes());
        out[68..72].copy_from_slice(&self.hotspot.to_le_bytes());
        out[72..76].copy_from_slice(&self.max_vol.to_le_bytes());
        out[76..80].copy_from_slice(&self.pitch.to_le_bytes());
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoundObjectRef {
    pub sound_file: String,
    pub params: SoundObjectParams,
}

impl SoundObjectRef {
    pub fn raw_params(&self) -> [u8; 80] {
        self.params.to_bytes()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RationalTrailer {
    pub timer: f32,
    pub state_stack: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EntityTrailer {
    Empty,
    Live {
        health: f32,
        rational: Option<RationalTrailer>,
        extra_bytes: Vec<u8>,
    },
    Raw(Vec<u8>),
}

impl EntityTrailer {
    pub fn from_bytes(bytes: &[u8]) -> Self {
        if bytes.is_empty() {
            return Self::Empty;
        }
        if bytes.len() == 4 {
            let health = f32::from_le_bytes(bytes[0..4].try_into().unwrap());
            return Self::Live {
                health,
                rational: None,
                extra_bytes: Vec::new(),
            };
        }
        if bytes.len() >= 12 {
            let health = f32::from_le_bytes(bytes[0..4].try_into().unwrap());
            let timer = f32::from_le_bytes(bytes[4..8].try_into().unwrap());
            let sc = i32::from_le_bytes(bytes[8..12].try_into().unwrap());
            if (0..=1024).contains(&sc) {
                let rat_end = 12 + (sc as usize) * 4;
                if rat_end <= bytes.len() {
                    let mut state_stack = Vec::with_capacity(sc as usize);
                    for i in 0..sc as usize {
                        let off = 12 + i * 4;
                        state_stack
                            .push(i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()));
                    }
                    let extra_bytes = bytes[rat_end..].to_vec();
                    return Self::Live {
                        health,
                        rational: Some(RationalTrailer { timer, state_stack }),
                        extra_bytes,
                    };
                }
            }
        }
        Self::Raw(bytes.to_vec())
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Empty => Vec::new(),
            Self::Live {
                health,
                rational: None,
                extra_bytes,
            } => {
                let mut out = Vec::with_capacity(4 + extra_bytes.len());
                out.extend_from_slice(&health.to_le_bytes());
                out.extend_from_slice(extra_bytes);
                out
            }
            Self::Live {
                health,
                rational: Some(rat),
                extra_bytes,
            } => {
                let mut out =
                    Vec::with_capacity(12 + rat.state_stack.len() * 4 + extra_bytes.len());
                out.extend_from_slice(&health.to_le_bytes());
                out.extend_from_slice(&rat.timer.to_le_bytes());
                out.extend_from_slice(&(rat.state_stack.len() as i32).to_le_bytes());
                for &state in &rat.state_stack {
                    out.extend_from_slice(&state.to_le_bytes());
                }
                out.extend_from_slice(extra_bytes);
                out
            }
            Self::Raw(bytes) => bytes.clone(),
        }
    }
}

/// Filename dictionary scope (`DPOS` / `DICT ... DEND`).
pub(crate) struct DictScope {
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

    pub(crate) fn read_filename(&self, r: &mut Reader<'_>) -> Result<String> {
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

pub(crate) fn read_wld_string(r: &mut Reader<'_>) -> Result<String> {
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
        params: SoundObjectParams::from_bytes(&raw_params),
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
                crate::wld_brush::read_brush(&mut r, &brush_dict)
                    .map_err(|e| e.with_context(format!("brush[{i}]")))?,
            );
        }
        let (has_psls, portal_sector_links) = if r.peek_tag() == Some(*b"PSLS") {
            (true, crate::wld_brush::read_portal_sector_links(&mut r)?)
        } else {
            (false, Vec::new())
        };
        r.expect_tag(*b"EOAR")?;

        // 6. Optional Terrain archive (TRAR ... EOTA)
        let (has_trar, terrain_count) = if r.peek_tag() == Some(*b"TRAR") {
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
            (true, tc)
        } else {
            (false, 0)
        };

        // 7. Brush dictionary end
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
            let trailer = EntityTrailer::from_bytes(&trailer_bytes);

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
                trailer,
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
            brushes,
            has_psls,
            portal_sector_links,
            has_trar,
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
                    s.vertices += sec.vertices.len();
                    s.polygons += sec.polygons.len();
                    s.bsp_nodes += sec.bsp_nodes.len();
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

    /// Exports brush geometry (mip 0 per brush) as a Wavefront OBJ string in world space
    /// with normals (`vn`), UVs (`vt`), and `usemtl` material groups.
    pub fn to_obj(&self) -> String {
        crate::wld_brush::export_wld_to_obj(self)
    }

    /// Exports brush geometry (mip 0 per brush) as a Wavefront OBJ string in world space.
    pub fn export_brushes_obj(&self) -> String {
        self.to_obj()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WldStats {
    pub brushes: usize,
    pub mips: usize,
    pub sectors: usize,
    pub vertices: usize,
    pub polygons: usize,
    pub portals: usize,
    pub bsp_nodes: usize,
    pub entities: usize,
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
    fn sound_object_params_roundtrip() {
        let params = SoundObjectParams {
            dropped_out: 1,
            flags: 0x0000_0005,
            left_vol: 0.75,
            right_vol: 0.5,
            left_filter: 16384,
            right_filter: 32767,
            pitch_shift: 1.1,
            phase_shift: -0.25,
            delay: 0.05,
            delayed: 0.01,
            last_left_vol: 0.7,
            last_right_vol: 0.45,
            last_left_sample: -1234,
            last_right_sample: 5678,
            left_offset: 12.5,
            right_offset: 13.0,
            offset_delta: 0.25,
            falloff: 120.0,
            hotspot: 15.0,
            max_vol: 2.0,
            pitch: 1.25,
        };
        let bytes = params.to_bytes();
        let decoded = SoundObjectParams::from_bytes(&bytes);
        assert_eq!(decoded, params);
        assert_eq!(decoded.to_bytes(), bytes);
    }

    #[test]
    fn entity_trailer_roundtrip_variants() {
        // Empty
        let empty = EntityTrailer::from_bytes(&[]);
        assert_eq!(empty, EntityTrailer::Empty);
        assert!(empty.to_bytes().is_empty());

        // len == 4 (Live without rational)
        let bytes4 = 100.5f32.to_le_bytes();
        let live4 = EntityTrailer::from_bytes(&bytes4);
        assert_eq!(
            live4,
            EntityTrailer::Live {
                health: 100.5,
                rational: None,
                extra_bytes: Vec::new(),
            }
        );
        assert_eq!(live4.to_bytes(), bytes4.to_vec());

        // Live with RationalTrailer and no extra bytes
        let mut rat_bytes = Vec::new();
        rat_bytes.extend_from_slice(&75.0f32.to_le_bytes());
        rat_bytes.extend_from_slice(&12.25f32.to_le_bytes());
        rat_bytes.extend_from_slice(&2i32.to_le_bytes());
        rat_bytes.extend_from_slice(&0x0102_0304i32.to_le_bytes());
        rat_bytes.extend_from_slice(&(-5i32).to_le_bytes());
        let live_rat = EntityTrailer::from_bytes(&rat_bytes);
        assert_eq!(
            live_rat,
            EntityTrailer::Live {
                health: 75.0,
                rational: Some(RationalTrailer {
                    timer: 12.25,
                    state_stack: vec![0x0102_0304, -5],
                }),
                extra_bytes: Vec::new(),
            }
        );
        assert_eq!(live_rat.to_bytes(), rat_bytes);

        // Live with RationalTrailer and extra_bytes
        let mut rat_extra = rat_bytes.clone();
        rat_extra.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF, 0x42]);
        let live_extra = EntityTrailer::from_bytes(&rat_extra);
        assert_eq!(
            live_extra,
            EntityTrailer::Live {
                health: 75.0,
                rational: Some(RationalTrailer {
                    timer: 12.25,
                    state_stack: vec![0x0102_0304, -5],
                }),
                extra_bytes: vec![0xDE, 0xAD, 0xBE, 0xEF, 0x42],
            }
        );
        assert_eq!(live_extra.to_bytes(), rat_extra);

        // Raw fallback: len == 8
        let raw8 = vec![1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(
            EntityTrailer::from_bytes(&raw8),
            EntityTrailer::Raw(raw8.clone())
        );
        assert_eq!(EntityTrailer::from_bytes(&raw8).to_bytes(), raw8);

        // Raw fallback: negative stack count
        let mut raw_neg = Vec::new();
        raw_neg.extend_from_slice(&10.0f32.to_le_bytes());
        raw_neg.extend_from_slice(&1.0f32.to_le_bytes());
        raw_neg.extend_from_slice(&(-1i32).to_le_bytes());
        assert_eq!(
            EntityTrailer::from_bytes(&raw_neg),
            EntityTrailer::Raw(raw_neg.clone())
        );
        assert_eq!(EntityTrailer::from_bytes(&raw_neg).to_bytes(), raw_neg);

        // Raw fallback: stack count out of bounds
        let mut raw_oob = Vec::new();
        raw_oob.extend_from_slice(&10.0f32.to_le_bytes());
        raw_oob.extend_from_slice(&1.0f32.to_le_bytes());
        raw_oob.extend_from_slice(&5i32.to_le_bytes());
        assert_eq!(
            EntityTrailer::from_bytes(&raw_oob),
            EntityTrailer::Raw(raw_oob.clone())
        );
        assert_eq!(EntityTrailer::from_bytes(&raw_oob).to_bytes(), raw_oob);

        // Raw fallback: stack count > 1024
        let mut raw_huge = Vec::new();
        raw_huge.extend_from_slice(&10.0f32.to_le_bytes());
        raw_huge.extend_from_slice(&1.0f32.to_le_bytes());
        raw_huge.extend_from_slice(&1025i32.to_le_bytes());
        assert_eq!(
            EntityTrailer::from_bytes(&raw_huge),
            EntityTrailer::Raw(raw_huge.clone())
        );
        assert_eq!(EntityTrailer::from_bytes(&raw_huge).to_bytes(), raw_huge);
    }
}
