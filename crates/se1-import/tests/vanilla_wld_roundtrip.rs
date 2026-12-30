//! Integration test verifying lossless `.wld` binary round-tripping and JSON v1 patching
//! against local retail `.wld` files under `source/installed/` (skipped when absent).

use std::fs;
use std::path::{Path, PathBuf};

use se1_import::wld::{
    angles_to_rotation_matrix, encode_wld, export_wld_to_json, patch_wld_bytes_from_json,
    EntityTrailer, PropertyValue, WldFile, ENF_DELETED,
};

fn collect_wld_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_wld_files(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("wld"))
        {
            out.push(path);
        }
    }
}

fn installed_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("source")
        .join("installed")
}

fn run_json_parity_and_mutation_test(path: &Path, original: &[u8]) {
    let label = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("<unknown>");
    let base_wld = WldFile::parse(original).unwrap_or_else(|e| panic!("parse {label}: {e}"));

    // 1. Unmodified export -> patch -> re-parse structural parity
    let exported = export_wld_to_json(&base_wld);
    let (unmodified_bytes, summary) = patch_wld_bytes_from_json(original, &exported)
        .unwrap_or_else(|e| panic!("unmodified json patch {label}: {e}"));
    assert_eq!(summary.brush_textures_swapped, 0);
    assert_eq!(summary.entities_added, 0);
    assert_eq!(summary.entities_removed, 0);
    let reparsed =
        WldFile::parse(&unmodified_bytes).unwrap_or_else(|e| panic!("reparse {label}: {e}"));
    assert_eq!(
        reparsed.world_info, base_wld.world_info,
        "{label} world_info"
    );
    assert_eq!(
        reparsed.brush_dict_entries, base_wld.brush_dict_entries,
        "{label} brush_dict_entries"
    );
    assert_eq!(
        reparsed.entities.len(),
        base_wld.entities.len(),
        "{label} entity count"
    );
    assert_eq!(
        reparsed.next_entity_id, base_wld.next_entity_id,
        "{label} next_entity_id"
    );
    assert_eq!(
        reparsed.entity_order, base_wld.entity_order,
        "{label} entity_order"
    );
    assert_eq!(
        reparsed.entity_sector_links, base_wld.entity_sector_links,
        "{label} entity_sector_links"
    );
    for (a, b) in reparsed.entities.iter().zip(base_wld.entities.iter()) {
        assert_eq!(a.entity_id, b.entity_id, "{label} entity_id");
        assert_eq!(
            a.placement, b.placement,
            "{label} placement id={}",
            a.entity_id
        );
        assert_eq!(
            a.rotation, b.rotation,
            "{label} rotation id={}",
            a.entity_id
        );
        assert_eq!(a.flags, b.flags, "{label} flags id={}", a.entity_id);
    }

    // 2. Mutation test: move, rotate, edit string/float property, clone, delete, swap brush texture
    let target = base_wld
        .entities
        .iter()
        .find(|e| {
            (e.flags & ENF_DELETED) == 0
                && e.properties
                    .iter()
                    .any(|p| matches!(p.value, PropertyValue::String(_) | PropertyValue::Float(_)))
        })
        .unwrap_or_else(|| panic!("{label}: no suitable entity for mutation test"));
    let target_id = target.entity_id;
    let new_pos = [
        target.placement.position[0] + 1.5,
        target.placement.position[1] + 2.5,
        target.placement.position[2] - 0.5,
    ];
    let new_ang = [
        target.placement.angles[0] + 45.0,
        target.placement.angles[1],
        target.placement.angles[2],
    ];

    let mut prop_patch = String::new();
    let mut expected_str: Option<(u32, u8, String)> = None;
    let mut expected_flt: Option<(u32, u8, f32)> = None;
    for p in &target.properties {
        match &p.value {
            PropertyValue::String(_) if expected_str.is_none() => {
                let s = "OpenCityscapePatched".to_string();
                if !prop_patch.is_empty() {
                    prop_patch.push_str(", ");
                }
                prop_patch.push_str(&format!(
                    r#"{{"id": {}, "type": {}, "value": "{s}"}}"#,
                    p.id, p.prop_type
                ));
                expected_str = Some((p.id, p.prop_type, s));
            }
            PropertyValue::Float(v) if expected_flt.is_none() => {
                let nv = *v + 3.25;
                if !prop_patch.is_empty() {
                    prop_patch.push_str(", ");
                }
                prop_patch.push_str(&format!(
                    r#"{{"id": {}, "type": {}, "value": {nv}}}"#,
                    p.id, p.prop_type
                ));
                expected_flt = Some((p.id, p.prop_type, nv));
            }
            _ => {}
        }
    }

    let delete_id = base_wld
        .entities
        .iter()
        .find(|e| (e.flags & ENF_DELETED) == 0 && e.entity_id != target_id)
        .map(|e| e.entity_id)
        .unwrap_or_else(|| panic!("{label}: need a second live entity to delete"));

    let orig_tex = base_wld
        .brush_dict_entries
        .first()
        .cloned()
        .unwrap_or_default();
    let new_tex = "Textures\\OpenCityscape_TestSwap.tex";
    let swap_section = if !orig_tex.is_empty() {
        let escaped_orig = orig_tex.replace('\\', "\\\\");
        let escaped_new = new_tex.replace('\\', "\\\\");
        format!(r#""brush_texture_swaps": {{"{escaped_orig}": "{escaped_new}"}},"#)
    } else {
        String::new()
    };

    let patch_json = format!(
        r#"{{
  {swap_section}
  "entities": [
    {{
      "entity_id": {target_id},
      "position": [{px}, {py}, {pz}],
      "angles": [{ax}, {ay}, {az}],
      "properties": [{prop_patch}]
    }}
  ],
  "add_entities": [
    {{
      "clone_from_id": {target_id},
      "position": [{cx}, {cy}, {cz}]
    }}
  ],
  "remove_entity_ids": [{delete_id}]
}}"#,
        px = new_pos[0],
        py = new_pos[1],
        pz = new_pos[2],
        ax = new_ang[0],
        ay = new_ang[1],
        az = new_ang[2],
        cx = new_pos[0] + 10.0,
        cy = new_pos[1],
        cz = new_pos[2],
    );

    let (mutated_bytes, msum) = patch_wld_bytes_from_json(original, &patch_json)
        .unwrap_or_else(|e| panic!("mutation patch {label}: {e}"));
    assert_eq!(msum.entities_modified, 1, "{label}");
    assert_eq!(msum.entities_added, 1, "{label}");
    assert_eq!(msum.entities_removed, 1, "{label}");
    if !orig_tex.is_empty() {
        assert!(msum.brush_textures_swapped >= 1, "{label}");
    }

    let m =
        WldFile::parse(&mutated_bytes).unwrap_or_else(|e| panic!("reparse mutated {label}: {e}"));

    // Check moved/rotated/edited entity
    let mt = m
        .entities
        .iter()
        .find(|e| e.entity_id == target_id)
        .expect("mutated target entity");
    assert_eq!(mt.placement.position, new_pos, "{label} position");
    assert_eq!(mt.placement.angles, new_ang, "{label} angles");
    let expected_rot = angles_to_rotation_matrix(new_ang);
    for (a, b) in mt.rotation.iter().zip(expected_rot.iter()) {
        assert!(
            (a - b).abs() < 1e-6,
            "{label} rotation mismatch: {a} vs {b}"
        );
    }
    if let Some((pid, pt, ref s)) = expected_str {
        let p = mt
            .properties
            .iter()
            .find(|p| p.id == pid && p.prop_type == pt)
            .expect("edited string property");
        assert_eq!(p.value, PropertyValue::String(s.clone()), "{label}");
    }
    if let Some((pid, pt, f)) = expected_flt {
        let p = mt
            .properties
            .iter()
            .find(|p| p.id == pid && p.prop_type == pt)
            .expect("edited float property");
        match p.value {
            PropertyValue::Float(got) => assert!((got - f).abs() < 1e-4, "{label}"),
            _ => panic!("{label}: expected Float property"),
        }
    }

    // Check cloned entity
    let expected_new_id = base_wld.next_entity_id;
    assert_eq!(
        m.next_entity_id,
        expected_new_id + 1,
        "{label} next_entity_id"
    );
    assert!(
        m.entities.iter().any(|e| e.entity_id == expected_new_id),
        "{label}: cloned entity missing from entities"
    );
    assert!(
        m.entity_order.contains(&expected_new_id),
        "{label}: cloned entity missing from entity_order"
    );
    let template_in_sectors = base_wld
        .entity_sector_links
        .iter()
        .filter(|l| l.entity_ids.contains(&target_id))
        .count();
    let clone_in_sectors = m
        .entity_sector_links
        .iter()
        .filter(|l| l.entity_ids.contains(&expected_new_id))
        .count();
    assert_eq!(
        clone_in_sectors, template_in_sectors,
        "{label}: cloned entity sector links mismatch"
    );

    // Check deleted entity
    let md = m
        .entities
        .iter()
        .find(|e| e.entity_id == delete_id)
        .expect("deleted entity still in vector");
    assert_ne!(md.flags & ENF_DELETED, 0, "{label}: ENF_DELETED not set");
    assert!(
        !m.entity_order.contains(&delete_id),
        "{label}: deleted entity still in entity_order"
    );
    assert!(
        !m.entity_sector_links
            .iter()
            .any(|l| l.entity_ids.contains(&delete_id)),
        "{label}: deleted entity still in entity_sector_links"
    );

    // Check swapped brush texture
    if !orig_tex.is_empty() {
        assert!(
            m.brush_dict_entries.iter().any(|t| t == new_tex),
            "{label}: swapped brush texture not present"
        );
    }
}

fn run_wld2obj_smoke_test(label: &str, wld: &WldFile) {
    let obj = wld.to_obj();
    let mut v_count = 0usize;
    let mut vt_count = 0usize;
    let mut vn_count = 0usize;
    let mut mtl_count = 0usize;
    let mut f_count = 0usize;
    for line in obj.lines() {
        if line.starts_with("v ") {
            v_count += 1;
        } else if line.starts_with("vt ") {
            vt_count += 1;
        } else if line.starts_with("vn ") {
            vn_count += 1;
        } else if line.starts_with("usemtl ") {
            mtl_count += 1;
        } else if line.starts_with("f ") {
            f_count += 1;
            for tok in line.split_whitespace().skip(1) {
                let mut parts = tok.split('/');
                let vi: usize = parts
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| panic!("{label}: invalid face vertex index in '{line}'"));
                let vti: usize = parts
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| panic!("{label}: invalid face vt index in '{line}'"));
                let vni: usize = parts
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or_else(|| panic!("{label}: invalid face vn index in '{line}'"));
                assert!(
                    vi >= 1 && vi <= v_count,
                    "{label}: v index {vi} out of range 1..={v_count}"
                );
                assert!(
                    vti >= 1 && vti <= vt_count,
                    "{label}: vt index {vti} out of range 1..={vt_count}"
                );
                assert!(
                    vni >= 1 && vni <= vn_count,
                    "{label}: vn index {vni} out of range 1..={vn_count}"
                );
            }
        }
    }
    assert!(v_count > 0, "{label}: wld2obj emitted no vertices");
    assert!(vt_count > 0, "{label}: wld2obj emitted no UVs");
    assert!(vn_count > 0, "{label}: wld2obj emitted no normals");
    assert!(mtl_count > 0, "{label}: wld2obj emitted no usemtl");
    assert!(f_count > 0, "{label}: wld2obj emitted no faces");
    eprintln!(
        "WLD2OBJ OK: {label} v={v_count} vt={vt_count} vn={vn_count} usemtl={mtl_count} f={f_count} ({} bytes)",
        obj.len()
    );
}

#[test]
fn vanilla_wld_exact_roundtrip_and_json_patch() {
    let dir = installed_dir();
    if !dir.is_dir() {
        eprintln!(
            "skipping vanilla_wld_exact_roundtrip: {} not found",
            dir.display()
        );
        return;
    }
    let mut paths = Vec::new();
    collect_wld_files(&dir, &mut paths);
    paths.sort();
    if paths.is_empty() {
        eprintln!(
            "skipping vanilla_wld_exact_roundtrip: no .wld files under {}",
            dir.display()
        );
        return;
    }

    let mut failures = Vec::new();
    for path in &paths {
        let original = fs::read(path).expect("read .wld");
        let wld =
            WldFile::parse(&original).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        let stats = wld.stats();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        assert!(stats.brushes > 0, "{name}: expected non-zero brushes");
        assert!(stats.sectors > 0, "{name}: expected non-zero sectors");
        assert!(stats.polygons > 0, "{name}: expected non-zero polygons");
        assert!(stats.vertices > 0, "{name}: expected non-zero vertices");
        assert!(stats.bsp_nodes > 0, "{name}: expected non-zero bsp_nodes");
        eprintln!(
            "BRUSH STATS: {name:18} brushes={:3} sectors={:4} polygons={:5} vertices={:5} bsp_nodes={:5}",
            stats.brushes, stats.sectors, stats.polygons, stats.vertices, stats.bsp_nodes
        );
        let reencoded =
            encode_wld(&wld).unwrap_or_else(|e| panic!("encode {}: {e}", path.display()));
        if reencoded != original {
            // Check if exact structural parity holds (e.g. uninitialized nonzero C++ BOOL
            // values in `_2_CityScape.wld` normalized to 1 while retaining identical byte length).
            let reparsed =
                WldFile::parse(&reencoded).unwrap_or_else(|e| panic!("re-parse {name}: {e}"));
            let mut non_bool_diffs = Vec::new();
            let mut i = 0;
            while i < original.len().min(reencoded.len()) {
                if original[i] != reencoded[i] {
                    // Find start of 4-byte word by checking nearby EPT_BOOL (0x02) id_and_type tags.
                    let mut matched_bool = false;
                    for shift in 0..4 {
                        if i >= shift + 4 && i - shift + 4 <= original.len() {
                            let ws = i - shift;
                            let prev_type = original[ws - 4];
                            let orig_u =
                                u32::from_le_bytes(original[ws..ws + 4].try_into().unwrap());
                            let reenc_u =
                                u32::from_le_bytes(reencoded[ws..ws + 4].try_into().unwrap());
                            if prev_type == 0x02 && orig_u != 0 && reenc_u == 1 {
                                i = ws + 4;
                                matched_bool = true;
                                break;
                            }
                        }
                    }
                    if matched_bool {
                        continue;
                    }
                    non_bool_diffs.push(i);
                }
                i += 1;
            }
            if reencoded.len() == original.len()
                && non_bool_diffs.is_empty()
                && reparsed.entities.len() == wld.entities.len()
            {
                eprintln!(
                    "STRUCTURAL MATCH (same {} bytes, only nonzero EPT_BOOL normalized to 1): {}",
                    original.len(),
                    name
                );
            } else {
                let first_diff = original
                    .iter()
                    .zip(reencoded.iter())
                    .position(|(a, b)| a != b)
                    .unwrap_or_else(|| original.len().min(reencoded.len()));
                let diff_bytes = reencoded.len() as isize - original.len() as isize;
                failures.push(format!(
                    "{name}: orig={} reenc={} delta={:+}, first_diff=0x{first_diff:X}, non_bool_diffs={}",
                    original.len(),
                    reencoded.len(),
                    diff_bytes,
                    non_bool_diffs.len()
                ));
                continue;
            }
        } else {
            eprintln!("EXACT MATCH: {name} ({} bytes)", original.len());
        }

        if name.eq_ignore_ascii_case("DM_01_CS.wld")
            || name.eq_ignore_ascii_case("_1_wilderness.wld")
        {
            run_json_parity_and_mutation_test(path, &original);
            run_wld2obj_smoke_test(name, &wld);
        }
    }
    if !failures.is_empty() {
        panic!(
            "{} map(s) failed byte-for-byte parity:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

#[test]
fn vanilla_wld_phase2_trailer_and_sound_json_patch() {
    let dir = installed_dir();
    if !dir.is_dir() {
        eprintln!(
            "skipping vanilla_wld_phase2_trailer_and_sound_json_patch: {} not found",
            dir.display()
        );
        return;
    }
    let mut paths = Vec::new();
    collect_wld_files(&dir, &mut paths);
    paths.sort();

    let mut tested_trailer = false;
    let mut tested_trailer_extra = false;
    let mut tested_sound = false;

    for path in &paths {
        let original = fs::read(path).expect("read .wld");
        let wld =
            WldFile::parse(&original).unwrap_or_else(|e| panic!("parse {}: {e}", path.display()));
        let label = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        // Find a live entity with RationalTrailer (prefer one with extra_bytes)
        if !tested_trailer_extra {
            let candidate = wld
                .entities
                .iter()
                .find(|e| {
                    (e.flags & ENF_DELETED) == 0
                        && matches!(
                            &e.trailer,
                            EntityTrailer::Live {
                                rational: Some(_),
                                extra_bytes,
                                ..
                            } if !extra_bytes.is_empty()
                        )
                })
                .or_else(|| {
                    if tested_trailer {
                        None
                    } else {
                        wld.entities.iter().find(|e| {
                            (e.flags & ENF_DELETED) == 0
                                && matches!(
                                    &e.trailer,
                                    EntityTrailer::Live {
                                        rational: Some(_),
                                        ..
                                    }
                                )
                        })
                    }
                });

            if let Some(ent) = candidate {
                let EntityTrailer::Live {
                    health,
                    rational: Some(rat),
                    extra_bytes,
                } = &ent.trailer
                else {
                    unreachable!();
                };
                let new_health = health + 25.5;
                let new_timer = rat.timer + 1.25;
                let mut new_stack = rat.state_stack.clone();
                new_stack.push(0x0001_0002);
                let stack_json = format!(
                    "[{}]",
                    new_stack
                        .iter()
                        .map(|v| v.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                let patch = format!(
                    r#"{{
  "entities": [
    {{
      "entity_id": {id},
      "trailer": {{
        "health": {new_health},
        "timer": {new_timer},
        "state_stack": {stack_json}
      }}
    }}
  ]
}}"#,
                    id = ent.entity_id
                );
                let (patched_bytes, sum) = patch_wld_bytes_from_json(&original, &patch)
                    .unwrap_or_else(|e| panic!("trailer patch {label}: {e}"));
                assert_eq!(sum.entities_modified, 1);
                let reparsed = WldFile::parse(&patched_bytes)
                    .unwrap_or_else(|e| panic!("reparse trailer {label}: {e}"));
                let pent = reparsed
                    .entities
                    .iter()
                    .find(|e| e.entity_id == ent.entity_id)
                    .expect("patched trailer entity");
                match &pent.trailer {
                    EntityTrailer::Live {
                        health: h2,
                        rational: Some(rat2),
                        extra_bytes: extra2,
                    } => {
                        assert!((h2 - new_health).abs() < 1e-4, "{label} health");
                        assert!((rat2.timer - new_timer).abs() < 1e-4, "{label} timer");
                        assert_eq!(rat2.state_stack, new_stack, "{label} state_stack");
                        assert_eq!(extra2, extra_bytes, "{label} extra_bytes preserved");
                    }
                    other => panic!("{label}: unexpected trailer variant: {other:?}"),
                }
                eprintln!(
                    "TRAILER PATCH OK: {label} entity_id={} extra_bytes={}",
                    ent.entity_id,
                    extra_bytes.len()
                );
                tested_trailer = true;
                if !extra_bytes.is_empty() {
                    tested_trailer_extra = true;
                }
            }
        }

        // Find a live entity with a SoundObject property
        if !tested_sound {
            if let Some((ent, prop, snd)) = wld.entities.iter().find_map(|e| {
                if (e.flags & ENF_DELETED) != 0 {
                    return None;
                }
                e.properties.iter().find_map(|p| match &p.value {
                    PropertyValue::SoundObject(s) => Some((e, p, s)),
                    _ => None,
                })
            }) {
                let new_falloff = snd.params.falloff + 42.0;
                let new_hotspot = snd.params.hotspot + 3.5;
                let new_max_vol = 1.75f32;
                let new_pitch = 1.125f32;
                let new_flags: u32 = 0x0000_000B;
                let patch = format!(
                    r#"{{
  "entities": [
    {{
      "entity_id": {id},
      "properties": [
        {{
          "id": {pid},
          "type": {ptype},
          "value": {{
            "params": {{
              "falloff": {new_falloff},
              "hotspot": {new_hotspot},
              "max_vol": {new_max_vol},
              "pitch": {new_pitch},
              "flags": "0x{new_flags:08X}"
            }}
          }}
        }}
      ]
    }}
  ]
}}"#,
                    id = ent.entity_id,
                    pid = prop.id,
                    ptype = prop.prop_type,
                );
                let (patched_bytes, sum) = patch_wld_bytes_from_json(&original, &patch)
                    .unwrap_or_else(|e| panic!("sound patch {label}: {e}"));
                assert_eq!(sum.entities_modified, 1);
                let reparsed = WldFile::parse(&patched_bytes)
                    .unwrap_or_else(|e| panic!("reparse sound {label}: {e}"));
                let pent = reparsed
                    .entities
                    .iter()
                    .find(|e| e.entity_id == ent.entity_id)
                    .expect("patched sound entity");
                let pprop = pent
                    .properties
                    .iter()
                    .find(|p| p.id == prop.id && p.prop_type == prop.prop_type)
                    .expect("patched sound property");
                match &pprop.value {
                    PropertyValue::SoundObject(s2) => {
                        assert_eq!(
                            s2.sound_file, snd.sound_file,
                            "{label} sound_file preserved"
                        );
                        assert!(
                            (s2.params.falloff - new_falloff).abs() < 1e-4,
                            "{label} falloff"
                        );
                        assert!(
                            (s2.params.hotspot - new_hotspot).abs() < 1e-4,
                            "{label} hotspot"
                        );
                        assert!(
                            (s2.params.max_vol - new_max_vol).abs() < 1e-4,
                            "{label} max_vol"
                        );
                        assert!((s2.params.pitch - new_pitch).abs() < 1e-4, "{label} pitch");
                        assert_eq!(s2.params.flags as u32, new_flags, "{label} flags");
                        assert_eq!(
                            s2.params.dropped_out, snd.params.dropped_out,
                            "{label} untouched dropped_out"
                        );
                    }
                    other => panic!("{label}: unexpected property variant: {other:?}"),
                }
                eprintln!(
                    "SOUND PATCH OK: {label} entity_id={} prop_id={}",
                    ent.entity_id, prop.id
                );
                tested_sound = true;
            }
        }

        if tested_trailer && tested_trailer_extra && tested_sound {
            break;
        }
    }

    assert!(
        tested_trailer,
        "no vanilla entity with RationalTrailer found"
    );
    assert!(tested_sound, "no vanilla entity with SoundObject found");
}
