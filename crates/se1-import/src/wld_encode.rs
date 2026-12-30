//! Lossless Serious Engine 1 (Build 10000) `.wld` binary encoder.

use std::collections::HashMap;

use crate::wld::{
    encode_cp1252, AnimObjectRef, EntityInstance, EntityProperty, ModelObjectRef, PropertyValue,
    SoundObjectRef, TextureObjectRef, WldFile, WorldInfo, EPT_ANGLE, EPT_ANGLE3D, EPT_ANIMATION,
    EPT_ANIMOBJECT, EPT_BOOL, EPT_COLOR, EPT_ENTITYPTR, EPT_ENUM, EPT_FILENAME, EPT_FILENAMENODEP,
    EPT_FLAGS, EPT_FLOAT, EPT_FLOAT3D, EPT_FLOATAABBOX3D, EPT_FLOATMATRIX3D, EPT_FLOATPLANE3D,
    EPT_FLOATQUAT3D, EPT_ILLUMINATIONTYPE, EPT_INDEX, EPT_MODELINSTANCE, EPT_MODELOBJECT,
    EPT_PLACEMENT3D, EPT_RANGE, EPT_SOUNDOBJECT, EPT_STRING, EPT_STRINGTRANS, RT_BRUSH,
    RT_EDITORMODEL, RT_FIELDBRUSH, RT_ILLEGAL, RT_MODEL, RT_NONE, RT_SKAEDITORMODEL, RT_SKAMODEL,
    RT_TERRAIN, RT_VOID,
};
use crate::{Error, Result, Writer};

/// Filename dictionary builder preserving seed entries at their original indices.
struct DictBuilder {
    enabled: bool,
    entries: Vec<String>,
    index: HashMap<String, i32>,
}

impl DictBuilder {
    fn new(enabled: bool, seed: &[String]) -> Self {
        let mut entries = Vec::with_capacity(seed.len());
        let mut index = HashMap::with_capacity(seed.len());
        if enabled {
            for (i, s) in seed.iter().enumerate() {
                entries.push(s.clone());
                index.entry(s.clone()).or_insert(i as i32);
            }
        }
        Self {
            enabled,
            entries,
            index,
        }
    }

    fn write_filename(&mut self, w: &mut Writer, s: &str) {
        if self.enabled {
            let idx = if let Some(&existing) = self.index.get(s) {
                existing
            } else {
                let next = self.entries.len() as i32;
                self.entries.push(s.to_owned());
                self.index.insert(s.to_owned(), next);
                next
            };
            w.write_i32(idx);
        } else {
            w.write_dfnm(s);
        }
    }

    fn flush_dict(&self, w: &mut Writer) {
        w.write_tag(*b"DICT");
        w.write_i32(self.entries.len() as i32);
        for entry in &self.entries {
            w.write_dfnm(entry);
        }
        w.write_tag(*b"DEND");
    }
}

fn write_wld_string(w: &mut Writer, s: &str) {
    let bytes = encode_cp1252(s);
    w.write_i32(bytes.len() as i32);
    w.write_bytes(&bytes);
}

fn write_world_info(w: &mut Writer, wi: &WorldInfo, mut dict: Option<&mut DictBuilder>) {
    w.write_tag(*b"WLIF");
    if wi.has_dtrs {
        w.write_tag(*b"DTRS");
    }
    write_wld_string(w, &wi.world_name);
    w.write_u32(wi.spawn_flags);
    write_wld_string(w, &wi.description);
    if wi.has_ssm3 || !wi.missions.is_empty() {
        w.write_tag(*b"SSM3");
        w.write_i32(wi.missions.len() as i32);
        for m in &wi.missions {
            write_wld_string(w, &m.title);
            w.write_i32(m.faction);
            w.write_i32(m.mission_order);
            write_wld_string(w, &m.briefing);
            write_wld_string(w, &m.objective);
            if let Some(d) = dict.as_deref_mut() {
                d.write_filename(w, &m.thumbnail);
            } else {
                w.write_dfnm(&m.thumbnail);
            }
        }
    }
}

fn write_anim_object(w: &mut Writer, anim: &AnimObjectRef) {
    if anim.has_anob {
        w.write_tag(*b"ANOB");
        w.write_f32(anim.tm_anim_start);
        w.write_i32(anim.current_anim);
        w.write_i32(anim.last_anim);
        w.write_u32(anim.flags);
    } else {
        w.write_f32(anim.tm_anim_start);
        w.write_i32(anim.current_anim);
    }
}

fn write_texture_object(w: &mut Writer, tex: &TextureObjectRef, dict: &mut DictBuilder) {
    dict.write_filename(w, &tex.texture_file);
    write_anim_object(w, &tex.anim);
}

fn write_model_object(
    w: &mut Writer,
    model: &ModelObjectRef,
    dict: &mut DictBuilder,
) -> Result<()> {
    dict.write_filename(w, &model.model_file);
    write_anim_object(w, &model.anim);
    if let Some(blend_color) = model.blend_color {
        w.write_tag(*b"MODT");
        w.write_u32(blend_color);
    }
    w.write_u32(model.patch_mask);
    w.write_vec3_f32(model.stretch);
    w.write_u32(model.color_mask);

    match model.textures.len() {
        4 => {
            w.write_tag(*b"MTEX");
            for tex in &model.textures {
                write_texture_object(w, tex, dict);
            }
        }
        1 => {
            write_texture_object(w, &model.textures[0], dict);
        }
        other => {
            return Err(Error::new(
                w.len(),
                format!(
                    "model '{}' has unsupported texture slot count {other} (expected 1 or 4)",
                    model.model_file
                ),
            ));
        }
    }

    if !model.attachments.is_empty() {
        w.write_tag(*b"ATCH");
        w.write_i32(model.attachments.len() as i32);
        for att in &model.attachments {
            w.write_i32(att.position_idx);
            w.write_placement(att.relative_placement);
            write_model_object(w, &att.model, dict)?;
        }
    }

    Ok(())
}

fn write_sound_object(w: &mut Writer, sound: &SoundObjectRef, dict: &mut DictBuilder) {
    dict.write_filename(w, &sound.sound_file);
    w.write_bytes(&sound.raw_params);
}

fn write_properties(
    w: &mut Writer,
    props: &[EntityProperty],
    dict: &mut DictBuilder,
) -> Result<()> {
    w.write_tag(*b"PRPS");
    w.write_i32(props.len() as i32);
    for prop in props {
        let id_and_type = (prop.id << 8) | (prop.prop_type as u32);
        w.write_u32(id_and_type);
        match (prop.prop_type, &prop.value) {
            (EPT_ENUM, PropertyValue::Enum(v)) => w.write_i32(*v),
            (EPT_BOOL, PropertyValue::Bool(v)) => w.write_i32(if *v { 1 } else { 0 }),
            (EPT_FLOAT, PropertyValue::Float(v)) => w.write_f32(*v),
            (EPT_COLOR, PropertyValue::Color(v)) => w.write_u32(*v),
            (EPT_STRING, PropertyValue::String(s)) => write_wld_string(w, s),
            (EPT_RANGE, PropertyValue::Range(v)) => w.write_f32(*v),
            (EPT_ENTITYPTR, PropertyValue::EntityPtr(v)) => w.write_i32(*v),
            (EPT_FILENAME, PropertyValue::FileName(s)) => dict.write_filename(w, s),
            (EPT_INDEX, PropertyValue::Index(v)) => w.write_i32(*v),
            (EPT_ANIMATION, PropertyValue::Animation(v)) => w.write_i32(*v),
            (EPT_ILLUMINATIONTYPE, PropertyValue::IlluminationType(v)) => w.write_i32(*v),
            (EPT_FLOATAABBOX3D, PropertyValue::FloatAABBox3D(b)) => w.write_aabbox_f32(*b),
            (EPT_ANGLE, PropertyValue::Angle(v)) => w.write_f32(*v),
            (EPT_FLOAT3D, PropertyValue::Float3D(v)) => w.write_vec3_f32(*v),
            (EPT_ANGLE3D, PropertyValue::Angle3D(v)) => w.write_vec3_f32(*v),
            (EPT_FLOATPLANE3D, PropertyValue::FloatPlane3D(p)) => w.write_plane_f32(*p),
            (EPT_MODELOBJECT, PropertyValue::ModelObject(m)) => write_model_object(w, m, dict)?,
            (EPT_PLACEMENT3D, PropertyValue::Placement3D(p)) => w.write_placement(*p),
            (EPT_ANIMOBJECT, PropertyValue::AnimObject { texture_file, anim }) => {
                dict.write_filename(w, texture_file);
                write_anim_object(w, anim);
            }
            (EPT_FILENAMENODEP, PropertyValue::FileNameNoDep(s)) => w.write_string(s),
            (EPT_SOUNDOBJECT, PropertyValue::SoundObject(s)) => write_sound_object(w, s, dict),
            (EPT_STRINGTRANS, PropertyValue::StringTrans(s)) => {
                w.write_tag(*b"DTRS");
                write_wld_string(w, s);
            }
            (EPT_FLOATQUAT3D, PropertyValue::FloatQuat3D(q)) => w.write_quat_f32(*q),
            (EPT_FLOATMATRIX3D, PropertyValue::FloatMatrix3D(m)) => w.write_mat3_f32(*m),
            (EPT_FLAGS, PropertyValue::Flags(v)) => w.write_u32(*v),
            (EPT_MODELINSTANCE, _) => {
                return Err(Error::new(
                    w.len(),
                    format!(
                        "unsupported SKA property type EPT_MODELINSTANCE for prop_id={}",
                        prop.id
                    ),
                ));
            }
            (tag, _) => {
                return Err(Error::new(
                    w.len(),
                    format!(
                        "mismatched or unknown property type {tag} for prop_id={}",
                        prop.id
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn write_entity_body(w: &mut Writer, ent: &EntityInstance, dict: &mut DictBuilder) -> Result<()> {
    w.write_tag(*b"ENT4");
    w.write_u32(ent.entity_id);
    let data_size_patch = w.len();
    w.write_i32(0);
    let body_start = w.len();

    w.write_u32(ent.render_type);
    w.write_u32(ent.physics_flags);
    w.write_u32(ent.collision_flags);
    w.write_u32(ent.spawn_flags);
    w.write_u32(ent.flags);
    w.write_mat3_f32(ent.rotation);

    match ent.render_type {
        RT_ILLEGAL | RT_NONE | RT_VOID => {}
        RT_BRUSH | RT_FIELDBRUSH => {
            let bi = ent.brush_index.ok_or_else(|| {
                Error::new(
                    w.len(),
                    format!(
                        "entity id={} missing brush_index for render_type={}",
                        ent.entity_id, ent.render_type
                    ),
                )
            })?;
            w.write_i32(bi);
        }
        RT_TERRAIN => {
            let ti = ent.terrain_index.ok_or_else(|| {
                Error::new(
                    w.len(),
                    format!(
                        "entity id={} missing terrain_index for RT_TERRAIN",
                        ent.entity_id
                    ),
                )
            })?;
            w.write_i32(ti);
        }
        RT_MODEL | RT_EDITORMODEL => {
            let model = ent.model.as_ref().ok_or_else(|| {
                Error::new(
                    w.len(),
                    format!(
                        "entity id={} missing model for render_type={}",
                        ent.entity_id, ent.render_type
                    ),
                )
            })?;
            write_model_object(w, model, dict)?;
        }
        RT_SKAMODEL | RT_SKAEDITORMODEL => {
            return Err(Error::new(
                w.len(),
                format!(
                    "unsupported SKA render_type={} on entity id={}",
                    ent.render_type, ent.entity_id
                ),
            ));
        }
        other => {
            return Err(Error::new(
                w.len(),
                format!("unknown render_type={other} on entity id={}", ent.entity_id),
            ));
        }
    }

    if let Some((parent_id, rel)) = ent.parent {
        w.write_tag(*b"PART");
        w.write_i32(parent_id);
        w.write_placement(rel);
    }

    write_properties(w, &ent.properties, dict)?;

    if ent.has_ligh || !ent.light_layers.is_empty() {
        w.write_tag(*b"LIGH");
        w.write_i32(ent.light_layers.len() as i32);
        for layer in &ent.light_layers {
            for &val in layer {
                w.write_i32(val);
            }
        }
    }

    w.write_bytes(&ent.trailer_bytes);

    let data_size = w.len() - body_start;
    w.patch_i32(data_size_patch, data_size as i32);
    Ok(())
}

/// Encodes a [`WldFile`] back into Serious Engine 1 (Build 10000) `.wld` binary format.
pub fn encode_wld(wld: &WldFile) -> Result<Vec<u8>> {
    let mut w = Writer::with_capacity(wld.raw_brush_payload.len().saturating_add(4096));

    // 1. Optional BUIV header
    if let Some(major) = wld.build_major {
        w.write_tag(*b"BUIV");
        w.write_i32(major);
    }

    // 2. WRLD tag
    w.write_tag(*b"WRLD");

    // 3. Optional brush-section WLIF (outside dictionary mode)
    if let Some(bwi) = &wld.brush_world_info {
        write_world_info(&mut w, bwi, None);
    }

    // 4. Brush dictionary & raw payload
    if wld.has_brush_dict {
        w.write_tag(*b"DPOS");
        let brush_dpos_patch = w.len();
        w.write_i32(0);

        w.write_bytes(&wld.raw_brush_payload);

        let brush_dict_offset = w.len();
        w.patch_i32(brush_dpos_patch, brush_dict_offset as i32);

        w.write_tag(*b"DICT");
        w.write_i32(wld.brush_dict_entries.len() as i32);
        for entry in &wld.brush_dict_entries {
            w.write_dfnm(entry);
        }
        w.write_tag(*b"DEND");
    } else {
        w.write_bytes(&wld.raw_brush_payload);
    }

    // 5. State dictionary seed (preserves existing indices 0..N-1)
    let mut state_dict = DictBuilder::new(wld.has_state_dict, &wld.state_dict_entries);
    let state_dpos_patch = if wld.has_state_dict {
        w.write_tag(*b"DPOS");
        let patch = w.len();
        w.write_i32(0);
        Some(patch)
    } else {
        None
    };

    // 6. World state (WSTA)
    w.write_tag(*b"WSTA");
    w.write_i32(wld.state_version);

    write_world_info(&mut w, &wld.world_info, Some(&mut state_dict));
    w.write_u32(wld.background_color);

    if wld.has_nfid {
        w.write_tag(*b"NFID");
        w.write_u32(wld.next_entity_id);
    }

    w.write_tag(*b"BGVW");
    w.write_i32(wld.bg_viewer_id);

    w.write_tag(*b"BRDP");
    w.write_string(&wld.backdrop.up_file);
    w.write_string(&wld.backdrop.front_file);
    w.write_string(&wld.backdrop.right_file);
    for &p in &wld.backdrop.params {
        w.write_f32(p);
    }

    w.write_tag(*b"BDRO");
    w.write_string(&wld.backdrop_object);

    w.write_tag(*b"VWPS");
    w.write_placement(wld.view_focus);
    w.write_f32(wld.view_target_dist);

    if let Some((tf, td)) = wld.thumb_focus {
        w.write_tag(*b"TBPS");
        w.write_placement(tf);
        w.write_f32(td);
    }

    // Pass 1: Entity headers (ENs2 / ENTs)
    if wld.entity_by_id {
        w.write_tag(*b"ENs2");
    } else {
        w.write_tag(*b"ENTs");
    }
    w.write_i32(wld.entities.len() as i32);
    for ent in &wld.entities {
        if wld.entity_by_id {
            w.write_u32(ent.entity_id);
        }
        state_dict.write_filename(&mut w, &ent.class_file);
        w.write_placement(ent.placement);
    }

    // Pass 2: Entity bodies (ENT4)
    for ent in &wld.entities {
        write_entity_body(&mut w, ent, &mut state_dict)?;
    }

    // ENOR
    if wld.has_enor {
        w.write_tag(*b"ENOR");
        w.write_i32(wld.entity_order.len() as i32);
        for &id in &wld.entity_order {
            w.write_u32(id);
        }
    }

    // ESL2 ... ESLE
    if wld.has_esl2 {
        w.write_tag(*b"ESL2");
        w.write_i32(1); // version
        let size_patch = w.len();
        w.write_i32(0);
        let payload_start = w.len();
        for link in &wld.entity_sector_links {
            w.write_i32(link.sector_index);
            w.write_i32(link.entity_ids.len() as i32);
            for &id in &link.entity_ids {
                w.write_u32(id);
            }
        }
        w.write_i32(-1); // terminator sentinel
        let chunk_size = w.len() - payload_start;
        w.patch_i32(size_patch, chunk_size as i32);
        w.write_tag(*b"ESLE");
    }

    // Flush state dictionary
    if let Some(patch) = state_dpos_patch {
        let state_dict_offset = w.len();
        w.patch_i32(patch, state_dict_offset as i32);
        state_dict.flush_dict(&mut w);
    }

    // WEND
    w.write_tag(*b"WEND");
    Ok(w.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wld::{
        angles_to_rotation_matrix, BackdropParams, EntitySectorLink, MissionMeta, BPOF_PORTAL,
        ENF_ZONING,
    };
    use crate::Placement3D;

    fn build_synthetic_wld_bytes() -> Vec<u8> {
        let mut w = Writer::new();
        w.write_tag(*b"BUIV");
        w.write_i32(10000);
        w.write_tag(*b"WRLD");

        // Brush WLIF
        w.write_tag(*b"WLIF");
        w.write_tag(*b"DTRS");
        w.write_string("SynthMap");
        w.write_u32(3);
        w.write_string("Synthetic test map");
        w.write_tag(*b"SSM3");
        w.write_i32(1);
        w.write_string("Mission 1");
        w.write_i32(2);
        w.write_i32(1);
        w.write_string("Briefing");
        w.write_string("Objective");
        w.write_dfnm("Textures\\Thumb.tex");

        // Brush DPOS
        w.write_tag(*b"DPOS");
        let bdict_patch = w.len();
        w.write_i32(0);

        // Minimal BRAR
        w.write_tag(*b"BRAR");
        w.write_i32(1);
        w.write_tag(*b"BR3D");
        w.write_i32(14);
        w.write_i32(1);
        w.write_tag(*b"BRMP");
        w.write_f32(1000.0);
        w.write_i32(1);
        w.write_tag(*b"BSC ");
        w.write_i32(3);
        w.write_string("Sec0");
        w.write_u32(0xFFFFFFFF);
        w.write_u32(0x808080FF);
        w.write_u32(0);
        w.write_u32(0);
        w.write_u32(0);
        w.write_tag(*b"VTXs");
        w.write_i32(3);
        for v in [[0.0f64, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in v {
                w.write_f64(c);
            }
        }
        w.write_tag(*b"PLNs");
        w.write_i32(1);
        for c in [0.0f64, 0.0, 1.0, 0.0] {
            w.write_f64(c);
        }
        w.write_tag(*b"EDGs");
        w.write_i32(3);
        for e in [[0i32, 1], [1, 2], [2, 0]] {
            w.write_i32(e[0]);
            w.write_i32(e[1]);
        }
        w.write_tag(*b"BPOs");
        w.write_i32(4);
        w.write_i32(1);
        w.write_i32(0);
        w.write_u32(0xFFFFFFFF);
        w.write_u32(BPOF_PORTAL);
        for _ in 0..3 {
            w.write_i32(0);
            for _ in 0..6 {
                w.write_f32(0.0);
            }
            w.write_bytes(&[0u8; 4]);
            w.write_u32(0xFFFFFFFF);
        }
        w.write_bytes(&[0u8; 8]);
        w.write_i32(3);
        for e in [0u32, 1, 2] {
            w.write_u32(e);
        }
        w.write_i32(3);
        for v in [0i32, 1, 2] {
            w.write_i32(v);
        }
        w.write_i32(3);
        for ti in [0i32, 1, 2] {
            w.write_i32(ti);
        }
        w.write_tag(*b"LSHM");
        w.write_bytes(&[0u8; 24]);
        w.write_u32(0xFFFFFFFF);
        w.write_tag(*b"BREN");
        w.write_tag(*b"EOAR");

        let bdict_off = w.len();
        w.patch_i32(bdict_patch, bdict_off as i32);
        w.write_tag(*b"DICT");
        w.write_i32(1);
        w.write_dfnm("Textures\\Wall.tex");
        w.write_tag(*b"DEND");

        // State DPOS
        w.write_tag(*b"DPOS");
        let sdict_patch = w.len();
        w.write_i32(0);

        w.write_tag(*b"WSTA");
        w.write_i32(9);
        w.write_tag(*b"WLIF");
        w.write_string("SynthMap");
        w.write_u32(3);
        w.write_string("Synthetic test map");
        w.write_tag(*b"SSM3");
        w.write_i32(1);
        w.write_string("Mission 1");
        w.write_i32(2);
        w.write_i32(1);
        w.write_string("Briefing");
        w.write_string("Objective");
        w.write_i32(1); // thumb dict idx

        w.write_u32(0x112233FF); // background_color
        w.write_tag(*b"NFID");
        w.write_u32(3);
        w.write_tag(*b"BGVW");
        w.write_i32(-1);
        w.write_tag(*b"BRDP");
        w.write_string("up.tex");
        w.write_string("front.tex");
        w.write_string("right.tex");
        for i in 0..12 {
            w.write_f32(i as f32);
        }
        w.write_tag(*b"BDRO");
        w.write_string("obj.mdl");
        w.write_tag(*b"VWPS");
        w.write_placement(Placement3D {
            position: [1.0, 2.0, 3.0],
            angles: [4.0, 5.0, 6.0],
        });
        w.write_f32(12.5);
        w.write_tag(*b"TBPS");
        w.write_placement(Placement3D {
            position: [0.0; 3],
            angles: [0.0; 3],
        });
        w.write_f32(8.0);

        // ENs2 with 2 entities
        w.write_tag(*b"ENs2");
        w.write_i32(2);
        w.write_u32(1);
        w.write_i32(0); // WorldBase.ecl
        w.write_placement(Placement3D {
            position: [10.0, 0.0, 0.0],
            angles: [0.0; 3],
        });
        w.write_u32(2);
        w.write_i32(2); // Marker.ecl
        w.write_placement(Placement3D {
            position: [1.0, 2.0, 3.0],
            angles: [90.0, 0.0, 0.0],
        });

        // Entity 1 body (brush + trailer)
        w.write_tag(*b"ENT4");
        w.write_u32(1);
        let ds1 = w.len();
        w.write_i32(0);
        let b1 = w.len();
        w.write_u32(RT_BRUSH);
        w.write_u32(0);
        w.write_u32(0);
        w.write_u32(0);
        w.write_u32(ENF_ZONING);
        w.write_mat3_f32(angles_to_rotation_matrix([0.0, 0.0, 0.0]));
        w.write_i32(0);
        w.write_tag(*b"PRPS");
        w.write_i32(0);
        w.write_bytes(&[0xDE, 0xAD, 0xBE, 0xEF]);
        w.patch_i32(ds1, (w.len() - b1) as i32);

        // Entity 2 body (model + props + LIGH)
        w.write_tag(*b"ENT4");
        w.write_u32(2);
        let ds2 = w.len();
        w.write_i32(0);
        let b2 = w.len();
        w.write_u32(RT_MODEL);
        w.write_u32(1);
        w.write_u32(2);
        w.write_u32(3);
        w.write_u32(0);
        w.write_mat3_f32(angles_to_rotation_matrix([90.0, 0.0, 0.0]));
        // Model object
        w.write_i32(3); // model file
        w.write_tag(*b"ANOB");
        w.write_f32(0.0);
        w.write_i32(0);
        w.write_i32(0);
        w.write_u32(0);
        w.write_u32(0); // patch_mask
        w.write_vec3_f32([1.0, 1.0, 1.0]);
        w.write_u32(0xFFFFFFFF);
        w.write_i32(1); // texture
        w.write_f32(0.0);
        w.write_i32(0);
        // PART
        w.write_tag(*b"PART");
        w.write_i32(1);
        w.write_placement(Placement3D {
            position: [0.0; 3],
            angles: [0.0; 3],
        });
        // PRPS
        w.write_tag(*b"PRPS");
        w.write_i32(2);
        w.write_u32((5 << 8) | EPT_STRING as u32);
        w.write_string("Spawn01");
        w.write_u32((6 << 8) | EPT_FLOAT as u32);
        w.write_f32(3.5);
        // LIGH (empty)
        w.write_tag(*b"LIGH");
        w.write_i32(0);
        w.patch_i32(ds2, (w.len() - b2) as i32);

        // ENOR
        w.write_tag(*b"ENOR");
        w.write_i32(2);
        w.write_u32(1);
        w.write_u32(2);

        // ESL2
        w.write_tag(*b"ESL2");
        w.write_i32(1);
        let esl_patch = w.len();
        w.write_i32(0);
        let esl_start = w.len();
        w.write_i32(0);
        w.write_i32(1);
        w.write_u32(2);
        w.write_i32(-1);
        w.patch_i32(esl_patch, (w.len() - esl_start) as i32);
        w.write_tag(*b"ESLE");

        let sdict_off = w.len();
        w.patch_i32(sdict_patch, sdict_off as i32);
        w.write_tag(*b"DICT");
        w.write_i32(4);
        w.write_dfnm("Classes\\WorldBase.ecl");
        w.write_dfnm("Textures\\Thumb.tex");
        w.write_dfnm("Classes\\Marker.ecl");
        w.write_dfnm("Models\\Test.mdl");
        w.write_tag(*b"DEND");

        w.write_tag(*b"WEND");
        w.into_inner()
    }

    #[test]
    fn synthetic_wld_round_trips_byte_for_byte() {
        let original = build_synthetic_wld_bytes();
        let parsed = WldFile::parse(&original).expect("parse synthetic wld");
        let reencoded = encode_wld(&parsed).expect("encode synthetic wld");
        assert_eq!(reencoded, original);

        // Also ensure helper structs stay matched
        assert_eq!(parsed.backdrop.up_file, "up.tex");
        assert_eq!(
            parsed.world_info.missions,
            vec![MissionMeta {
                title: "Mission 1".into(),
                faction: 2,
                mission_order: 1,
                briefing: "Briefing".into(),
                objective: "Objective".into(),
                thumbnail: "Textures\\Thumb.tex".into(),
            }]
        );
        assert_eq!(
            parsed.entity_sector_links,
            vec![EntitySectorLink {
                sector_index: 0,
                entity_ids: vec![2],
            }]
        );
        let _ = BackdropParams {
            up_file: String::new(),
            front_file: String::new(),
            right_file: String::new(),
            params: [0.0; 12],
        };
    }

    #[test]
    fn angles_to_rotation_matrix_identity_and_yaw90() {
        let id = angles_to_rotation_matrix([0.0, 0.0, 0.0]);
        let expected_id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        for (a, b) in id.iter().zip(expected_id.iter()) {
            assert!((a - b).abs() < 1e-6);
        }

        let yaw90 = angles_to_rotation_matrix([90.0, 0.0, 0.0]);
        // heading=90: [0, 0, 1; 0, 1, 0; -1, 0, 0]
        let expected = [0.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0];
        for (a, b) in yaw90.iter().zip(expected.iter()) {
            assert!((a - b).abs() < 1e-6, "got {yaw90:?}, expected {expected:?}");
        }
    }
}
