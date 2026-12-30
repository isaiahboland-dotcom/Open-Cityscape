//! JSON v1 export and patch workflow for Serious Engine 1 `.wld` files.

use crate::json_mini::{parse_json, to_json_pretty, JsonValue};
use crate::wld::{
    angles_to_rotation_matrix, EntityProperty, EntityTrailer, MissionMeta, PropertyValue,
    SoundObjectParams, WldFile, ENF_DELETED, EPT_ANGLE, EPT_ANGLE3D, EPT_ANIMATION, EPT_ANIMOBJECT,
    EPT_BOOL, EPT_COLOR, EPT_ENTITYPTR, EPT_ENUM, EPT_FILENAME, EPT_FILENAMENODEP, EPT_FLAGS,
    EPT_FLOAT, EPT_FLOAT3D, EPT_FLOATAABBOX3D, EPT_FLOATMATRIX3D, EPT_FLOATPLANE3D,
    EPT_FLOATQUAT3D, EPT_ILLUMINATIONTYPE, EPT_INDEX, EPT_MODELOBJECT, EPT_PLACEMENT3D, EPT_RANGE,
    EPT_SOUNDOBJECT, EPT_STRING, EPT_STRINGTRANS,
};
use crate::wld_encode::encode_wld;
use crate::{AaBBox3f, Error, Placement3D, Plane3f, Result};

/// Summary of modifications applied by [`apply_wld_json_patch`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WldPatchSummary {
    pub world_updated: bool,
    pub brush_textures_swapped: usize,
    pub entities_modified: usize,
    pub entities_added: usize,
    pub entities_removed: usize,
}

fn prop_type_name(prop_type: u8) -> &'static str {
    match prop_type {
        EPT_ENUM => "Enum",
        EPT_BOOL => "Bool",
        EPT_FLOAT => "Float",
        EPT_COLOR => "Color",
        EPT_STRING => "String",
        EPT_RANGE => "Range",
        EPT_ENTITYPTR => "EntityPtr",
        EPT_FILENAME => "FileName",
        EPT_INDEX => "Index",
        EPT_ANIMATION => "Animation",
        EPT_ILLUMINATIONTYPE => "IlluminationType",
        EPT_FLOATAABBOX3D => "FloatAABBox3D",
        EPT_ANGLE => "Angle",
        EPT_FLOAT3D => "Float3D",
        EPT_ANGLE3D => "Angle3D",
        EPT_FLOATPLANE3D => "FloatPlane3D",
        EPT_MODELOBJECT => "ModelObject",
        EPT_PLACEMENT3D => "Placement3D",
        EPT_ANIMOBJECT => "AnimObject",
        EPT_FILENAMENODEP => "FileNameNoDep",
        EPT_SOUNDOBJECT => "SoundObject",
        EPT_STRINGTRANS => "StringTrans",
        EPT_FLOATQUAT3D => "FloatQuat3D",
        EPT_FLOATMATRIX3D => "FloatMatrix3D",
        EPT_FLAGS => "Flags",
        _ => "Unknown",
    }
}

fn format_hex_u32(v: u32) -> String {
    format!("0x{v:08X}")
}

fn parse_u32_hex_or_int(val: &JsonValue, ctx: &str) -> Result<u32> {
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        let hex = trimmed
            .strip_prefix("0x")
            .or_else(|| trimmed.strip_prefix("0X"));
        if let Some(h) = hex {
            return u32::from_str_radix(h, 16)
                .map_err(|_| Error::new(0, format!("invalid hex u32 '{s}' for {ctx}")));
        }
        return trimmed
            .parse::<u32>()
            .map_err(|_| Error::new(0, format!("invalid integer string '{s}' for {ctx}")));
    }
    if let Some(u) = val.as_u64() {
        if u <= u32::MAX as u64 {
            return Ok(u as u32);
        }
    }
    Err(Error::new(
        0,
        format!("expected u32 or \"0xRRGGBBAA\" string for {ctx}"),
    ))
}

fn f32_slice_to_json(vals: &[f32]) -> JsonValue {
    JsonValue::Array(vals.iter().map(|&v| JsonValue::Number(v as f64)).collect())
}

fn parse_f32_array<const N: usize>(val: &JsonValue, ctx: &str) -> Result<[f32; N]> {
    let arr = val
        .as_array()
        .ok_or_else(|| Error::new(0, format!("expected array of {N} numbers for {ctx}")))?;
    if arr.len() != N {
        return Err(Error::new(
            0,
            format!("expected {N} numbers for {ctx}, got {}", arr.len()),
        ));
    }
    let mut out = [0.0f32; N];
    for (i, item) in arr.iter().enumerate() {
        out[i] = item
            .as_f64()
            .ok_or_else(|| Error::new(0, format!("expected number at {ctx}[{i}]")))?
            as f32;
    }
    Ok(out)
}

fn placement_to_json(p: Placement3D) -> JsonValue {
    JsonValue::Object(vec![
        ("position".into(), f32_slice_to_json(&p.position)),
        ("angles".into(), f32_slice_to_json(&p.angles)),
    ])
}

fn parse_placement(val: &JsonValue, ctx: &str) -> Result<Placement3D> {
    let pos = val
        .get("position")
        .ok_or_else(|| Error::new(0, format!("missing 'position' in {ctx}")))?;
    let ang = val
        .get("angles")
        .ok_or_else(|| Error::new(0, format!("missing 'angles' in {ctx}")))?;
    Ok(Placement3D {
        position: parse_f32_array::<3>(pos, &format!("{ctx}.position"))?,
        angles: parse_f32_array::<3>(ang, &format!("{ctx}.angles"))?,
    })
}

fn prop_value_to_json(value: &PropertyValue) -> JsonValue {
    match value {
        PropertyValue::Enum(v)
        | PropertyValue::EntityPtr(v)
        | PropertyValue::Index(v)
        | PropertyValue::Animation(v)
        | PropertyValue::IlluminationType(v) => JsonValue::Number(*v as f64),
        PropertyValue::Bool(v) => JsonValue::Bool(*v),
        PropertyValue::Float(v) | PropertyValue::Range(v) | PropertyValue::Angle(v) => {
            JsonValue::Number(*v as f64)
        }
        PropertyValue::Color(v) | PropertyValue::Flags(v) => JsonValue::Str(format_hex_u32(*v)),
        PropertyValue::String(s)
        | PropertyValue::FileName(s)
        | PropertyValue::FileNameNoDep(s)
        | PropertyValue::StringTrans(s) => JsonValue::Str(s.clone()),
        PropertyValue::FloatAABBox3D(b) => JsonValue::Object(vec![
            ("min".into(), f32_slice_to_json(&b.min)),
            ("max".into(), f32_slice_to_json(&b.max)),
        ]),
        PropertyValue::Float3D(v) | PropertyValue::Angle3D(v) => f32_slice_to_json(v),
        PropertyValue::FloatPlane3D(p) => JsonValue::Object(vec![
            ("normal".into(), f32_slice_to_json(&p.normal)),
            ("distance".into(), JsonValue::Number(p.distance as f64)),
        ]),
        PropertyValue::ModelObject(m) => JsonValue::Object(vec![
            ("model_file".into(), JsonValue::Str(m.model_file.clone())),
            (
                "textures".into(),
                JsonValue::Array(
                    m.textures
                        .iter()
                        .map(|t| JsonValue::Str(t.texture_file.clone()))
                        .collect(),
                ),
            ),
        ]),
        PropertyValue::Placement3D(p) => placement_to_json(*p),
        PropertyValue::AnimObject { texture_file, anim } => JsonValue::Object(vec![
            ("texture_file".into(), JsonValue::Str(texture_file.clone())),
            (
                "current_anim".into(),
                JsonValue::Number(anim.current_anim as f64),
            ),
        ]),
        PropertyValue::SoundObject(s) => JsonValue::Object(vec![
            ("sound_file".into(), JsonValue::Str(s.sound_file.clone())),
            ("params".into(), sound_params_to_json(&s.params)),
        ]),
        PropertyValue::FloatQuat3D(q) => f32_slice_to_json(q),
        PropertyValue::FloatMatrix3D(m) => f32_slice_to_json(m),
    }
}

fn sound_params_to_json(p: &SoundObjectParams) -> JsonValue {
    JsonValue::Object(vec![
        (
            "dropped_out".into(),
            JsonValue::Number(p.dropped_out as f64),
        ),
        (
            "flags".into(),
            JsonValue::Str(format_hex_u32(p.flags as u32)),
        ),
        ("left_vol".into(), JsonValue::Number(p.left_vol as f64)),
        ("right_vol".into(), JsonValue::Number(p.right_vol as f64)),
        (
            "left_filter".into(),
            JsonValue::Number(p.left_filter as f64),
        ),
        (
            "right_filter".into(),
            JsonValue::Number(p.right_filter as f64),
        ),
        (
            "pitch_shift".into(),
            JsonValue::Number(p.pitch_shift as f64),
        ),
        (
            "phase_shift".into(),
            JsonValue::Number(p.phase_shift as f64),
        ),
        ("delay".into(), JsonValue::Number(p.delay as f64)),
        ("delayed".into(), JsonValue::Number(p.delayed as f64)),
        (
            "last_left_vol".into(),
            JsonValue::Number(p.last_left_vol as f64),
        ),
        (
            "last_right_vol".into(),
            JsonValue::Number(p.last_right_vol as f64),
        ),
        (
            "last_left_sample".into(),
            JsonValue::Number(p.last_left_sample as f64),
        ),
        (
            "last_right_sample".into(),
            JsonValue::Number(p.last_right_sample as f64),
        ),
        (
            "left_offset".into(),
            JsonValue::Number(p.left_offset as f64),
        ),
        (
            "right_offset".into(),
            JsonValue::Number(p.right_offset as f64),
        ),
        (
            "offset_delta".into(),
            JsonValue::Number(p.offset_delta as f64),
        ),
        ("falloff".into(), JsonValue::Number(p.falloff as f64)),
        ("hotspot".into(), JsonValue::Number(p.hotspot as f64)),
        ("max_vol".into(), JsonValue::Number(p.max_vol as f64)),
        ("pitch".into(), JsonValue::Number(p.pitch as f64)),
    ])
}

fn apply_sound_params_patch(p: &mut SoundObjectParams, val: &JsonValue, ctx: &str) -> Result<()> {
    if val.as_object().is_none() {
        return Err(Error::new(0, format!("{ctx}.params must be an object")));
    }
    let patch_f32 = |field: &mut f32, key: &str| -> Result<()> {
        if let Some(v) = val.get(key) {
            if !matches!(v, JsonValue::Null) {
                *field = v.as_f64().ok_or_else(|| {
                    Error::new(0, format!("expected number for {ctx}.params.{key}"))
                })? as f32;
            }
        }
        Ok(())
    };
    let patch_i32 = |field: &mut i32, key: &str| -> Result<()> {
        if let Some(v) = val.get(key) {
            *field = v
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected integer for {ctx}.params.{key}")))?
                as i32;
        }
        Ok(())
    };
    let patch_i16 = |field: &mut i16, key: &str| -> Result<()> {
        if let Some(v) = val.get(key) {
            *field = v
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected integer for {ctx}.params.{key}")))?
                as i16;
        }
        Ok(())
    };
    patch_i32(&mut p.dropped_out, "dropped_out")?;
    if let Some(v) = val.get("flags") {
        p.flags = parse_u32_hex_or_int(v, &format!("{ctx}.params.flags"))? as i32;
    }
    patch_f32(&mut p.left_vol, "left_vol")?;
    patch_f32(&mut p.right_vol, "right_vol")?;
    patch_i32(&mut p.left_filter, "left_filter")?;
    patch_i32(&mut p.right_filter, "right_filter")?;
    patch_f32(&mut p.pitch_shift, "pitch_shift")?;
    patch_f32(&mut p.phase_shift, "phase_shift")?;
    patch_f32(&mut p.delay, "delay")?;
    patch_f32(&mut p.delayed, "delayed")?;
    patch_f32(&mut p.last_left_vol, "last_left_vol")?;
    patch_f32(&mut p.last_right_vol, "last_right_vol")?;
    patch_i16(&mut p.last_left_sample, "last_left_sample")?;
    patch_i16(&mut p.last_right_sample, "last_right_sample")?;
    patch_f32(&mut p.left_offset, "left_offset")?;
    patch_f32(&mut p.right_offset, "right_offset")?;
    patch_f32(&mut p.offset_delta, "offset_delta")?;
    patch_f32(&mut p.falloff, "falloff")?;
    patch_f32(&mut p.hotspot, "hotspot")?;
    patch_f32(&mut p.max_vol, "max_vol")?;
    patch_f32(&mut p.pitch, "pitch")?;
    Ok(())
}

fn apply_entity_trailer_patch(
    trailer: &mut EntityTrailer,
    val: &JsonValue,
    ctx: &str,
) -> Result<()> {
    if val.as_object().is_none() {
        return Err(Error::new(0, format!("{ctx}.trailer must be an object")));
    }
    if let EntityTrailer::Live {
        health, rational, ..
    } = trailer
    {
        if let Some(hv) = val.get("health") {
            if !matches!(hv, JsonValue::Null) {
                *health = hv.as_f64().ok_or_else(|| {
                    Error::new(0, format!("expected number for {ctx}.trailer.health"))
                })? as f32;
            }
        }
        if let Some(rat) = rational.as_mut() {
            if let Some(tv) = val.get("timer") {
                if !matches!(tv, JsonValue::Null) {
                    rat.timer = tv.as_f64().ok_or_else(|| {
                        Error::new(0, format!("expected number for {ctx}.trailer.timer"))
                    })? as f32;
                }
            }
            if let Some(sv) = val.get("state_stack") {
                let arr = sv.as_array().ok_or_else(|| {
                    Error::new(0, format!("{ctx}.trailer.state_stack must be an array"))
                })?;
                let mut stack = Vec::with_capacity(arr.len());
                for (i, item) in arr.iter().enumerate() {
                    stack.push(item.as_i64().ok_or_else(|| {
                        Error::new(
                            0,
                            format!("expected integer at {ctx}.trailer.state_stack[{i}]"),
                        )
                    })? as i32);
                }
                rat.state_stack = stack;
            }
        }
    }
    Ok(())
}

fn missions_to_json(missions: &[MissionMeta]) -> JsonValue {
    JsonValue::Array(
        missions
            .iter()
            .map(|m| {
                JsonValue::Object(vec![
                    ("title".into(), JsonValue::Str(m.title.clone())),
                    ("faction".into(), JsonValue::Number(m.faction as f64)),
                    (
                        "mission_order".into(),
                        JsonValue::Number(m.mission_order as f64),
                    ),
                    ("briefing".into(), JsonValue::Str(m.briefing.clone())),
                    ("objective".into(), JsonValue::Str(m.objective.clone())),
                    ("thumbnail".into(), JsonValue::Str(m.thumbnail.clone())),
                ])
            })
            .collect(),
    )
}

fn parse_missions(val: &JsonValue) -> Result<Vec<MissionMeta>> {
    let arr = val
        .as_array()
        .ok_or_else(|| Error::new(0, "world.missions must be an array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .ok_or_else(|| Error::new(0, format!("missions[{i}].title must be a string")))?
            .to_owned();
        let faction = item.get("faction").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let mission_order = item
            .get("mission_order")
            .and_then(|v| v.as_i64())
            .unwrap_or(0) as i32;
        let briefing = item
            .get("briefing")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let objective = item
            .get("objective")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let thumbnail = item
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        out.push(MissionMeta {
            title,
            faction,
            mission_order,
            briefing,
            objective,
            thumbnail,
        });
    }
    Ok(out)
}

/// Exports a [`WldFile`] to the JSON v1 interchange format.
pub fn export_wld_to_json(wld: &WldFile) -> String {
    let wi = &wld.world_info;
    let world_obj = JsonValue::Object(vec![
        ("world_name".into(), JsonValue::Str(wi.world_name.clone())),
        (
            "spawn_flags".into(),
            JsonValue::Number(wi.spawn_flags as f64),
        ),
        ("description".into(), JsonValue::Str(wi.description.clone())),
        (
            "background_color".into(),
            JsonValue::Str(format_hex_u32(wld.background_color)),
        ),
        (
            "bg_viewer_id".into(),
            JsonValue::Number(wld.bg_viewer_id as f64),
        ),
        (
            "backdrop".into(),
            JsonValue::Object(vec![
                (
                    "up_file".into(),
                    JsonValue::Str(wld.backdrop.up_file.clone()),
                ),
                (
                    "front_file".into(),
                    JsonValue::Str(wld.backdrop.front_file.clone()),
                ),
                (
                    "right_file".into(),
                    JsonValue::Str(wld.backdrop.right_file.clone()),
                ),
                ("params".into(), f32_slice_to_json(&wld.backdrop.params)),
            ]),
        ),
        (
            "backdrop_object".into(),
            JsonValue::Str(wld.backdrop_object.clone()),
        ),
        ("missions".into(), missions_to_json(&wi.missions)),
    ]);

    let brush_textures = JsonValue::Array(
        wld.brush_dict_entries
            .iter()
            .map(|s| JsonValue::Str(s.clone()))
            .collect(),
    );

    let entities = JsonValue::Array(
        wld.entities
            .iter()
            .map(|ent| {
                let name_val = match ent.display_name() {
                    Some(n) => JsonValue::Str(n.to_owned()),
                    None => JsonValue::Null,
                };
                let parent_val = match ent.parent {
                    Some((pid, _)) => JsonValue::Number(pid as f64),
                    None => JsonValue::Null,
                };
                let props = JsonValue::Array(
                    ent.properties
                        .iter()
                        .map(|p| {
                            JsonValue::Object(vec![
                                ("id".into(), JsonValue::Number(p.id as f64)),
                                ("type".into(), JsonValue::Number(p.prop_type as f64)),
                                (
                                    "type_name".into(),
                                    JsonValue::Str(prop_type_name(p.prop_type).to_owned()),
                                ),
                                ("value".into(), prop_value_to_json(&p.value)),
                            ])
                        })
                        .collect(),
                );
                let mut fields = vec![
                    ("entity_id".into(), JsonValue::Number(ent.entity_id as f64)),
                    ("class_file".into(), JsonValue::Str(ent.class_file.clone())),
                    ("name".into(), name_val),
                    (
                        "position".into(),
                        f32_slice_to_json(&ent.placement.position),
                    ),
                    ("angles".into(), f32_slice_to_json(&ent.placement.angles)),
                    ("flags".into(), JsonValue::Number(ent.flags as f64)),
                    (
                        "spawn_flags".into(),
                        JsonValue::Number(ent.spawn_flags as f64),
                    ),
                    (
                        "physics_flags".into(),
                        JsonValue::Number(ent.physics_flags as f64),
                    ),
                    (
                        "collision_flags".into(),
                        JsonValue::Number(ent.collision_flags as f64),
                    ),
                    ("parent".into(), parent_val),
                ];
                if let EntityTrailer::Live {
                    health,
                    rational,
                    extra_bytes,
                } = &ent.trailer
                {
                    let mut tfields = vec![("health".into(), JsonValue::Number(*health as f64))];
                    if let Some(rat) = rational {
                        tfields.push(("timer".into(), JsonValue::Number(rat.timer as f64)));
                        tfields.push((
                            "state_stack".into(),
                            JsonValue::Array(
                                rat.state_stack
                                    .iter()
                                    .map(|&s| JsonValue::Number(s as f64))
                                    .collect(),
                            ),
                        ));
                    }
                    tfields.push((
                        "extra_bytes_len".into(),
                        JsonValue::Number(extra_bytes.len() as f64),
                    ));
                    fields.push(("trailer".into(), JsonValue::Object(tfields)));
                }
                fields.push(("properties".into(), props));
                JsonValue::Object(fields)
            })
            .collect(),
    );

    let root = JsonValue::Object(vec![
        ("version".into(), JsonValue::Number(1.0)),
        ("world".into(), world_obj),
        ("brush_textures".into(), brush_textures),
        ("entities".into(), entities),
    ]);

    to_json_pretty(&root)
}

fn apply_property_value_update(
    existing: &mut PropertyValue,
    prop_type: u8,
    val: &JsonValue,
    ctx: &str,
) -> Result<()> {
    // Non-finite floats serialize as JSON null per RFC 8259; preserve original value on round-trip.
    if matches!(val, JsonValue::Null) {
        return Ok(());
    }
    match (prop_type, existing) {
        (EPT_ENUM, PropertyValue::Enum(v)) => {
            *v = val
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32;
        }
        (EPT_BOOL, PropertyValue::Bool(v)) => {
            *v = val
                .as_bool()
                .ok_or_else(|| Error::new(0, format!("expected bool for {ctx}")))?;
        }
        (EPT_FLOAT, PropertyValue::Float(v)) => {
            *v = val
                .as_f64()
                .ok_or_else(|| Error::new(0, format!("expected f32 for {ctx}")))?
                as f32;
        }
        (EPT_COLOR, PropertyValue::Color(v)) => {
            *v = parse_u32_hex_or_int(val, ctx)?;
        }
        (EPT_STRING, PropertyValue::String(s)) => {
            *s = val
                .as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned();
        }
        (EPT_RANGE, PropertyValue::Range(v)) => {
            *v = val
                .as_f64()
                .ok_or_else(|| Error::new(0, format!("expected f32 for {ctx}")))?
                as f32;
        }
        (EPT_ENTITYPTR, PropertyValue::EntityPtr(v)) => {
            *v = val
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32;
        }
        (EPT_FILENAME, PropertyValue::FileName(s)) => {
            *s = val
                .as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned();
        }
        (EPT_INDEX, PropertyValue::Index(v)) => {
            *v = val
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32;
        }
        (EPT_ANIMATION, PropertyValue::Animation(v)) => {
            *v = val
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32;
        }
        (EPT_ILLUMINATIONTYPE, PropertyValue::IlluminationType(v)) => {
            *v = val
                .as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32;
        }
        (EPT_FLOATAABBOX3D, PropertyValue::FloatAABBox3D(b)) => {
            let min = val
                .get("min")
                .ok_or_else(|| Error::new(0, format!("missing 'min' for {ctx}")))?;
            let max = val
                .get("max")
                .ok_or_else(|| Error::new(0, format!("missing 'max' for {ctx}")))?;
            *b = AaBBox3f {
                min: parse_f32_array::<3>(min, &format!("{ctx}.min"))?,
                max: parse_f32_array::<3>(max, &format!("{ctx}.max"))?,
            };
        }
        (EPT_ANGLE, PropertyValue::Angle(v)) => {
            *v = val
                .as_f64()
                .ok_or_else(|| Error::new(0, format!("expected f32 for {ctx}")))?
                as f32;
        }
        (EPT_FLOAT3D, PropertyValue::Float3D(v)) => {
            *v = parse_f32_array::<3>(val, ctx)?;
        }
        (EPT_ANGLE3D, PropertyValue::Angle3D(v)) => {
            *v = parse_f32_array::<3>(val, ctx)?;
        }
        (EPT_FLOATPLANE3D, PropertyValue::FloatPlane3D(p)) => {
            let normal = val
                .get("normal")
                .ok_or_else(|| Error::new(0, format!("missing 'normal' for {ctx}")))?;
            let distance = val
                .get("distance")
                .and_then(|v| v.as_f64())
                .ok_or_else(|| Error::new(0, format!("missing 'distance' for {ctx}")))?;
            *p = Plane3f {
                normal: parse_f32_array::<3>(normal, &format!("{ctx}.normal"))?,
                distance: distance as f32,
            };
        }
        (EPT_MODELOBJECT, PropertyValue::ModelObject(m)) => {
            if let Some(mf) = val.get("model_file").and_then(|v| v.as_str()) {
                m.model_file = mf.to_owned();
            }
            if let Some(texs) = val.get("textures").and_then(|v| v.as_array()) {
                for (i, t) in texs.iter().enumerate() {
                    if let (Some(slot), Some(path)) = (m.textures.get_mut(i), t.as_str()) {
                        slot.texture_file = path.to_owned();
                    }
                }
            }
        }
        (EPT_PLACEMENT3D, PropertyValue::Placement3D(p)) => {
            *p = parse_placement(val, ctx)?;
        }
        (EPT_ANIMOBJECT, PropertyValue::AnimObject { texture_file, anim }) => {
            if let Some(tf) = val.get("texture_file").and_then(|v| v.as_str()) {
                *texture_file = tf.to_owned();
            }
            if let Some(ca) = val.get("current_anim").and_then(|v| v.as_i64()) {
                anim.current_anim = ca as i32;
            }
        }
        (EPT_FILENAMENODEP, PropertyValue::FileNameNoDep(s)) => {
            *s = val
                .as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned();
        }
        (EPT_SOUNDOBJECT, PropertyValue::SoundObject(s)) => {
            if let Some(sf) = val.get("sound_file").and_then(|v| v.as_str()) {
                s.sound_file = sf.to_owned();
            }
            if let Some(params_val) = val.get("params") {
                apply_sound_params_patch(&mut s.params, params_val, ctx)?;
            }
        }
        (EPT_STRINGTRANS, PropertyValue::StringTrans(s)) => {
            *s = val
                .as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned();
        }
        (EPT_FLOATQUAT3D, PropertyValue::FloatQuat3D(q)) => {
            *q = parse_f32_array::<4>(val, ctx)?;
        }
        (EPT_FLOATMATRIX3D, PropertyValue::FloatMatrix3D(m)) => {
            *m = parse_f32_array::<9>(val, ctx)?;
        }
        (EPT_FLAGS, PropertyValue::Flags(v)) => {
            *v = parse_u32_hex_or_int(val, ctx)?;
        }
        _ => {
            return Err(Error::new(
                0,
                format!("unsupported or mismatched property type {prop_type} for {ctx}"),
            ));
        }
    }
    Ok(())
}

fn new_scalar_property(
    id: u32,
    prop_type: u8,
    val: &JsonValue,
    ctx: &str,
) -> Result<EntityProperty> {
    let value = match prop_type {
        EPT_ENUM => PropertyValue::Enum(
            val.as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32,
        ),
        EPT_BOOL => PropertyValue::Bool(
            val.as_bool()
                .ok_or_else(|| Error::new(0, format!("expected bool for {ctx}")))?,
        ),
        EPT_FLOAT => PropertyValue::Float(
            val.as_f64()
                .ok_or_else(|| Error::new(0, format!("expected f32 for {ctx}")))?
                as f32,
        ),
        EPT_COLOR => PropertyValue::Color(parse_u32_hex_or_int(val, ctx)?),
        EPT_STRING => PropertyValue::String(
            val.as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned(),
        ),
        EPT_RANGE => PropertyValue::Range(
            val.as_f64()
                .ok_or_else(|| Error::new(0, format!("expected f32 for {ctx}")))?
                as f32,
        ),
        EPT_ENTITYPTR => PropertyValue::EntityPtr(
            val.as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32,
        ),
        EPT_FILENAME => PropertyValue::FileName(
            val.as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned(),
        ),
        EPT_INDEX => PropertyValue::Index(
            val.as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32,
        ),
        EPT_ANIMATION => PropertyValue::Animation(
            val.as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32,
        ),
        EPT_ILLUMINATIONTYPE => PropertyValue::IlluminationType(
            val.as_i64()
                .ok_or_else(|| Error::new(0, format!("expected i32 for {ctx}")))?
                as i32,
        ),
        EPT_ANGLE => PropertyValue::Angle(
            val.as_f64()
                .ok_or_else(|| Error::new(0, format!("expected f32 for {ctx}")))?
                as f32,
        ),
        EPT_FLOAT3D => PropertyValue::Float3D(parse_f32_array::<3>(val, ctx)?),
        EPT_ANGLE3D => PropertyValue::Angle3D(parse_f32_array::<3>(val, ctx)?),
        EPT_FILENAMENODEP => PropertyValue::FileNameNoDep(
            val.as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned(),
        ),
        EPT_STRINGTRANS => PropertyValue::StringTrans(
            val.as_str()
                .ok_or_else(|| Error::new(0, format!("expected string for {ctx}")))?
                .to_owned(),
        ),
        EPT_FLAGS => PropertyValue::Flags(parse_u32_hex_or_int(val, ctx)?),
        other => {
            return Err(Error::new(
                0,
                format!("cannot append non-scalar property type {other} for {ctx}"),
            ));
        }
    };
    Ok(EntityProperty {
        id,
        prop_type,
        value,
    })
}

fn apply_entity_properties(
    props: &mut Vec<EntityProperty>,
    prop_vals: &[JsonValue],
    ctx: &str,
) -> Result<()> {
    for (i, pv) in prop_vals.iter().enumerate() {
        let pctx = format!("{ctx}.properties[{i}]");
        let id = pv
            .get("id")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| Error::new(0, format!("missing numeric 'id' in {pctx}")))?
            as u32;
        let prop_type = pv
            .get("type")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| Error::new(0, format!("missing numeric 'type' in {pctx}")))?
            as u8;
        let value_json = pv
            .get("value")
            .ok_or_else(|| Error::new(0, format!("missing 'value' in {pctx}")))?;
        if let Some(existing) = props
            .iter_mut()
            .find(|p| p.id == id && p.prop_type == prop_type)
        {
            apply_property_value_update(&mut existing.value, prop_type, value_json, &pctx)?;
        } else {
            props.push(new_scalar_property(id, prop_type, value_json, &pctx)?);
        }
    }
    Ok(())
}

/// Applies a full or partial JSON v1 patch to a [`WldFile`].
pub fn apply_wld_json_patch(wld: &mut WldFile, json_str: &str) -> Result<WldPatchSummary> {
    let root = parse_json(json_str)?;
    if root.as_object().is_none() {
        return Err(Error::new(0, "WLD JSON patch root must be an object"));
    }

    let mut summary = WldPatchSummary::default();

    // 1. world section
    if let Some(world) = root.get("world") {
        let mut changed = false;
        if let Some(name) = world.get("world_name").and_then(|v| v.as_str()) {
            wld.world_info.world_name = name.to_owned();
            if let Some(bwi) = &mut wld.brush_world_info {
                bwi.world_name = name.to_owned();
            }
            changed = true;
        }
        if let Some(sf) = world.get("spawn_flags").and_then(|v| v.as_u64()) {
            wld.world_info.spawn_flags = sf as u32;
            if let Some(bwi) = &mut wld.brush_world_info {
                bwi.spawn_flags = sf as u32;
            }
            changed = true;
        }
        if let Some(desc) = world.get("description").and_then(|v| v.as_str()) {
            wld.world_info.description = desc.to_owned();
            if let Some(bwi) = &mut wld.brush_world_info {
                bwi.description = desc.to_owned();
            }
            changed = true;
        }
        if let Some(missions_val) = world.get("missions") {
            let missions = parse_missions(missions_val)?;
            wld.world_info.missions = missions.clone();
            if let Some(bwi) = &mut wld.brush_world_info {
                bwi.missions = missions;
            }
            changed = true;
        }
        if let Some(bg) = world.get("background_color") {
            wld.background_color = parse_u32_hex_or_int(bg, "world.background_color")?;
            changed = true;
        }
        if let Some(bgv) = world.get("bg_viewer_id").and_then(|v| v.as_i64()) {
            wld.bg_viewer_id = bgv as i32;
            changed = true;
        }
        if let Some(bd) = world.get("backdrop") {
            if let Some(s) = bd.get("up_file").and_then(|v| v.as_str()) {
                wld.backdrop.up_file = s.to_owned();
                changed = true;
            }
            if let Some(s) = bd.get("front_file").and_then(|v| v.as_str()) {
                wld.backdrop.front_file = s.to_owned();
                changed = true;
            }
            if let Some(s) = bd.get("right_file").and_then(|v| v.as_str()) {
                wld.backdrop.right_file = s.to_owned();
                changed = true;
            }
            if let Some(p) = bd.get("params") {
                wld.backdrop.params = parse_f32_array::<12>(p, "world.backdrop.params")?;
                changed = true;
            }
        }
        if let Some(bo) = world.get("backdrop_object").and_then(|v| v.as_str()) {
            wld.backdrop_object = bo.to_owned();
            changed = true;
        }
        summary.world_updated = changed;
    }

    // 2. brush_textures (full array replacement)
    if let Some(bt_val) = root.get("brush_textures") {
        let arr = bt_val
            .as_array()
            .ok_or_else(|| Error::new(0, "brush_textures must be an array"))?;
        if arr.len() != wld.brush_dict_entries.len() {
            return Err(Error::new(
                0,
                format!(
                    "brush_textures length mismatch: patch has {}, wld has {}",
                    arr.len(),
                    wld.brush_dict_entries.len()
                ),
            ));
        }
        for (i, item) in arr.iter().enumerate() {
            let new_path = item
                .as_str()
                .ok_or_else(|| Error::new(0, format!("brush_textures[{i}] must be a string")))?;
            let old_path = wld.brush_dict_entries[i].clone();
            if old_path != new_path {
                wld.brush_dict_entries[i] = new_path.to_owned();
                for b in &mut wld.brushes {
                    for m in &mut b.mips {
                        for sec in &mut m.sectors {
                            for poly in &mut sec.polygons {
                                for layer in &mut poly.textures {
                                    if layer.texture_file == old_path {
                                        layer.texture_file = new_path.to_owned();
                                    }
                                }
                            }
                        }
                    }
                }
                summary.brush_textures_swapped += 1;
            }
        }
    }

    // 3. brush_texture_swaps (map old -> new, exact or case-insensitive)
    if let Some(swaps_val) = root.get("brush_texture_swaps") {
        let entries = swaps_val
            .as_object()
            .ok_or_else(|| Error::new(0, "brush_texture_swaps must be an object"))?;
        for (old_path, new_val) in entries {
            let new_path = new_val.as_str().ok_or_else(|| {
                Error::new(
                    0,
                    format!("brush_texture_swaps['{old_path}'] value must be a string"),
                )
            })?;
            let old_lower = old_path.to_ascii_lowercase();
            for entry in &mut wld.brush_dict_entries {
                if (*entry == *old_path || entry.to_ascii_lowercase() == old_lower)
                    && *entry != *new_path
                {
                    let prev = entry.clone();
                    *entry = new_path.to_owned();
                    for b in &mut wld.brushes {
                        for m in &mut b.mips {
                            for sec in &mut m.sectors {
                                for poly in &mut sec.polygons {
                                    for layer in &mut poly.textures {
                                        if layer.texture_file == prev
                                            || layer.texture_file.to_ascii_lowercase() == old_lower
                                        {
                                            layer.texture_file = new_path.to_owned();
                                        }
                                    }
                                }
                            }
                        }
                    }
                    summary.brush_textures_swapped += 1;
                }
            }
        }
    }

    // 4. entities (modify existing)
    if let Some(ents_val) = root.get("entities") {
        let arr = ents_val
            .as_array()
            .ok_or_else(|| Error::new(0, "entities must be an array"))?;
        for (i, ev) in arr.iter().enumerate() {
            let ctx = format!("entities[{i}]");
            let entity_id = ev
                .get("entity_id")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| Error::new(0, format!("missing numeric 'entity_id' in {ctx}")))?
                as u32;
            let ent = wld
                .entities
                .iter_mut()
                .find(|e| e.entity_id == entity_id)
                .ok_or_else(|| {
                    Error::new(
                        0,
                        format!("entity_id {entity_id} not found in world ({ctx})"),
                    )
                })?;

            if let Some(cf) = ev.get("class_file").and_then(|v| v.as_str()) {
                ent.class_file = cf.to_owned();
            }
            if let Some(pos) = ev.get("position") {
                ent.placement.position = parse_f32_array::<3>(pos, &format!("{ctx}.position"))?;
            }
            if let Some(ang) = ev.get("angles") {
                let new_angles = parse_f32_array::<3>(ang, &format!("{ctx}.angles"))?;
                if new_angles != ent.placement.angles {
                    ent.placement.angles = new_angles;
                    ent.rotation = angles_to_rotation_matrix(new_angles);
                }
            }
            if let Some(f) = ev.get("flags").and_then(|v| v.as_u64()) {
                ent.flags = f as u32;
            }
            if let Some(sf) = ev.get("spawn_flags").and_then(|v| v.as_u64()) {
                ent.spawn_flags = sf as u32;
            }
            if let Some(pf) = ev.get("physics_flags").and_then(|v| v.as_u64()) {
                ent.physics_flags = pf as u32;
            }
            if let Some(cf) = ev.get("collision_flags").and_then(|v| v.as_u64()) {
                ent.collision_flags = cf as u32;
            }
            if let Some(tv) = ev.get("trailer") {
                apply_entity_trailer_patch(&mut ent.trailer, tv, &ctx)?;
            }
            if let Some(pv) = ev.get("properties") {
                let parr = pv
                    .as_array()
                    .ok_or_else(|| Error::new(0, format!("{ctx}.properties must be an array")))?;
                apply_entity_properties(&mut ent.properties, parr, &ctx)?;
            }
            summary.entities_modified += 1;
        }
    }

    // 5. add_entities (clone from template)
    if let Some(adds_val) = root.get("add_entities") {
        let arr = adds_val
            .as_array()
            .ok_or_else(|| Error::new(0, "add_entities must be an array"))?;
        for (i, av) in arr.iter().enumerate() {
            let ctx = format!("add_entities[{i}]");
            let clone_from_id = av
                .get("clone_from_id")
                .and_then(|v| v.as_u64())
                .ok_or_else(|| Error::new(0, format!("missing numeric 'clone_from_id' in {ctx}")))?
                as u32;
            let mut new_ent = wld
                .entities
                .iter()
                .find(|e| e.entity_id == clone_from_id)
                .ok_or_else(|| {
                    Error::new(
                        0,
                        format!("clone_from_id {clone_from_id} not found in world ({ctx})"),
                    )
                })?
                .clone();

            let new_id = wld.next_entity_id;
            wld.next_entity_id = wld
                .next_entity_id
                .checked_add(1)
                .ok_or_else(|| Error::new(0, "next_entity_id overflow while adding entity"))?;
            new_ent.entity_id = new_id;

            if let Some(cf) = av.get("class_file").and_then(|v| v.as_str()) {
                new_ent.class_file = cf.to_owned();
            }
            if let Some(pos) = av.get("position") {
                new_ent.placement.position = parse_f32_array::<3>(pos, &format!("{ctx}.position"))?;
            }
            if let Some(ang) = av.get("angles") {
                let new_angles = parse_f32_array::<3>(ang, &format!("{ctx}.angles"))?;
                if new_angles != new_ent.placement.angles {
                    new_ent.placement.angles = new_angles;
                    new_ent.rotation = angles_to_rotation_matrix(new_angles);
                }
            }
            if let Some(f) = av.get("flags").and_then(|v| v.as_u64()) {
                new_ent.flags = f as u32;
            }
            if let Some(sf) = av.get("spawn_flags").and_then(|v| v.as_u64()) {
                new_ent.spawn_flags = sf as u32;
            }
            if let Some(tv) = av.get("trailer") {
                apply_entity_trailer_patch(&mut new_ent.trailer, tv, &ctx)?;
            }
            if let Some(pv) = av.get("properties") {
                let parr = pv
                    .as_array()
                    .ok_or_else(|| Error::new(0, format!("{ctx}.properties must be an array")))?;
                apply_entity_properties(&mut new_ent.properties, parr, &ctx)?;
            }

            let is_deleted = (new_ent.flags & ENF_DELETED) != 0;
            wld.entities.push(new_ent);

            if !is_deleted {
                wld.entity_order.push(new_id);
            }

            if let Some(sec_idx) = av.get("sector_index").and_then(|v| v.as_i64()) {
                let sec_idx = sec_idx as i32;
                if let Some(link) = wld
                    .entity_sector_links
                    .iter_mut()
                    .find(|l| l.sector_index == sec_idx)
                {
                    if !link.entity_ids.contains(&new_id) {
                        link.entity_ids.push(new_id);
                    }
                } else {
                    wld.entity_sector_links.push(crate::wld::EntitySectorLink {
                        sector_index: sec_idx,
                        entity_ids: vec![new_id],
                    });
                }
            } else {
                for link in &mut wld.entity_sector_links {
                    if link.entity_ids.contains(&clone_from_id)
                        && !link.entity_ids.contains(&new_id)
                    {
                        link.entity_ids.push(new_id);
                    }
                }
            }

            summary.entities_added += 1;
        }
    }

    // 6. remove_entity_ids
    if let Some(rem_val) = root.get("remove_entity_ids") {
        let arr = rem_val
            .as_array()
            .ok_or_else(|| Error::new(0, "remove_entity_ids must be an array"))?;
        for (i, rv) in arr.iter().enumerate() {
            let rem_id = rv.as_u64().ok_or_else(|| {
                Error::new(
                    0,
                    format!("remove_entity_ids[{i}] must be a numeric entity id"),
                )
            })? as u32;
            let ent = wld
                .entities
                .iter_mut()
                .find(|e| e.entity_id == rem_id)
                .ok_or_else(|| {
                    Error::new(
                        0,
                        format!("remove_entity_ids[{i}]: entity_id {rem_id} not found"),
                    )
                })?;
            ent.flags |= ENF_DELETED;
            wld.entity_order.retain(|&id| id != rem_id);
            for link in &mut wld.entity_sector_links {
                link.entity_ids.retain(|&id| id != rem_id);
            }
            summary.entities_removed += 1;
        }
    }

    Ok(summary)
}

/// Parses `base_bytes`, applies `patch_json`, encodes the result, and re-parses to verify
/// round-trip validity before returning the new `.wld` bytes and summary.
pub fn patch_wld_bytes_from_json(
    base_bytes: &[u8],
    patch_json: &str,
) -> Result<(Vec<u8>, WldPatchSummary)> {
    let mut wld = WldFile::parse(base_bytes)?;
    let summary = apply_wld_json_patch(&mut wld, patch_json)?;
    let encoded = encode_wld(&wld)?;
    let _reparsed = WldFile::parse(&encoded)
        .map_err(|e| e.with_context("round-trip verification failed after json patch"))?;
    Ok((encoded, summary))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wld::{BackdropParams, EntityInstance, EntitySectorLink, WorldInfo, RT_NONE};

    fn make_test_wld() -> WldFile {
        let mut ent = EntityInstance {
            entity_id: 1,
            class_file: "Classes\\Marker.ecl".into(),
            placement: Placement3D {
                position: [1.0, 2.0, 3.0],
                angles: [0.0, 0.0, 0.0],
            },
            render_type: RT_NONE,
            physics_flags: 0,
            collision_flags: 0,
            spawn_flags: 0,
            flags: 0,
            rotation: angles_to_rotation_matrix([0.0, 0.0, 0.0]),
            brush_index: None,
            terrain_index: None,
            model: None,
            parent: None,
            properties: vec![
                EntityProperty {
                    id: 1,
                    prop_type: EPT_STRING,
                    value: PropertyValue::String("MarkerA".into()),
                },
                EntityProperty {
                    id: 2,
                    prop_type: EPT_FLOAT,
                    value: PropertyValue::Float(5.0),
                },
            ],
            has_ligh: false,
            light_layers: Vec::new(),
            trailer: EntityTrailer::Empty,
            trailer_bytes: Vec::new(),
            trailer_bytes_skipped: 0,
        };
        // Give entity 1 a deliberately skewed rotation matrix to verify we DON'T overwrite it
        // when angles are unchanged.
        ent.rotation[0] = 0.9999;

        WldFile {
            build_major: Some(10000),
            brush_world_info: Some(WorldInfo {
                has_dtrs: false,
                world_name: "Orig".into(),
                spawn_flags: 0,
                description: "Desc".into(),
                has_ssm3: false,
                missions: Vec::new(),
            }),
            has_brush_dict: true,
            brush_dict_entries: vec!["Textures\\Wall.tex".into(), "Textures\\Floor.tex".into()],
            brushes: Vec::new(),
            has_psls: false,
            portal_sector_links: Vec::new(),
            has_trar: false,
            terrain_count: 0,
            has_state_dict: true,
            state_dict_entries: vec!["Classes\\Marker.ecl".into()],
            state_version: 9,
            world_info: WorldInfo {
                has_dtrs: false,
                world_name: "Orig".into(),
                spawn_flags: 0,
                description: "Desc".into(),
                has_ssm3: false,
                missions: Vec::new(),
            },
            background_color: 0x000000FF,
            has_nfid: true,
            next_entity_id: 2,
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
            entities: vec![ent],
            has_enor: true,
            entity_order: vec![1],
            has_esl2: true,
            entity_sector_links: vec![EntitySectorLink {
                sector_index: 0,
                entity_ids: vec![1],
            }],
        }
    }

    #[test]
    fn export_and_unmodified_patch_preserve_rotation_and_state() {
        let base_bytes = encode_wld(&make_test_wld()).unwrap();
        let parsed = WldFile::parse(&base_bytes).unwrap();
        let json = export_wld_to_json(&parsed);
        let (patched, summary) = patch_wld_bytes_from_json(&base_bytes, &json).unwrap();
        assert_eq!(summary.brush_textures_swapped, 0);
        let reparsed = WldFile::parse(&patched).unwrap();
        assert_eq!(reparsed.entities[0].rotation[0], 0.9999);
        assert_eq!(reparsed.world_info.world_name, "Orig");
    }

    #[test]
    fn partial_patch_mutates_world_textures_and_entities() {
        let base_bytes = encode_wld(&make_test_wld()).unwrap();
        let patch = r#"{
            "world": {
                "world_name": "PatchedWorld",
                "background_color": "0x112233FF"
            },
            "brush_texture_swaps": {
                "textures\\wall.tex": "Textures\\NewWall.tex"
            },
            "entities": [
                {
                    "entity_id": 1,
                    "position": [10, 20, 30],
                    "angles": [90, 0, 0],
                    "properties": [
                        { "id": 1, "type": 5, "value": "Renamed" },
                        { "id": 2, "type": 3, "value": 9.5 }
                    ]
                }
            ],
            "add_entities": [
                {
                    "clone_from_id": 1,
                    "position": [40, 50, 60]
                }
            ],
            "remove_entity_ids": [1]
        }"#;

        let (patched, summary) = patch_wld_bytes_from_json(&base_bytes, patch).unwrap();
        assert!(summary.world_updated);
        assert_eq!(summary.brush_textures_swapped, 1);
        assert_eq!(summary.entities_modified, 1);
        assert_eq!(summary.entities_added, 1);
        assert_eq!(summary.entities_removed, 1);

        let w = WldFile::parse(&patched).unwrap();
        assert_eq!(w.world_info.world_name, "PatchedWorld");
        assert_eq!(
            w.brush_world_info.as_ref().unwrap().world_name,
            "PatchedWorld"
        );
        assert_eq!(w.background_color, 0x112233FF);
        assert_eq!(w.brush_dict_entries[0], "Textures\\NewWall.tex");
        assert_eq!(w.next_entity_id, 3);
        assert_eq!(w.entities.len(), 2);

        let e1 = w.entities.iter().find(|e| e.entity_id == 1).unwrap();
        assert_eq!(e1.placement.position, [10.0, 20.0, 30.0]);
        assert_eq!(e1.rotation, angles_to_rotation_matrix([90.0, 0.0, 0.0]));
        assert_ne!(e1.flags & ENF_DELETED, 0);
        assert_eq!(
            e1.properties[0].value,
            PropertyValue::String("Renamed".into())
        );
        assert_eq!(e1.properties[1].value, PropertyValue::Float(9.5));

        let e2 = w.entities.iter().find(|e| e.entity_id == 2).unwrap();
        assert_eq!(e2.placement.position, [40.0, 50.0, 60.0]);
        assert_eq!(e2.flags & ENF_DELETED, 0);

        assert!(!w.entity_order.contains(&1));
        assert!(w.entity_order.contains(&2));
        assert!(!w.entity_sector_links[0].entity_ids.contains(&1));
        assert!(w.entity_sector_links[0].entity_ids.contains(&2));
    }

    #[test]
    fn rejects_brush_textures_length_mismatch() {
        let mut w = make_test_wld();
        let res = apply_wld_json_patch(&mut w, r#"{"brush_textures": ["only_one.tex"]}"#);
        assert!(res.is_err());
    }
}
