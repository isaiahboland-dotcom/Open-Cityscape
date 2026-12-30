//! Round-trip regression tests against vanilla animated dinosaur and weapon `.mdl` files.
//!
//! Skips cleanly when local retail archives under `source/installed/` are not present (e.g., CI).

use std::fs::{self, File};
use std::io::Read;
use std::path::PathBuf;

use se1_import::mdl::{encode_manifest_to_v10, export_mdl_to_anim_dir, MdlFile, MdlVersion};

const TARGETS: &[&str] = &[
    "CarniModels/Animals/Dinosaurs/Coelophysis/coelo_body.mdl",
    "CarniModels/Animals/Dinosaurs/Coelophysis_body.mdl",
    "CarniModels/Animals/Ambient_Animals/Alphadon/Alphadon.mdl",
    "CarniModels/Weapons/pistol/pistol.mdl",
    "CarniModels/Agent/legs_test.mdl",
];

fn gro_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../source/installed/Carnivores_CS_1_00.gro")
}

#[test]
fn test_vanilla_animated_mdl_round_trip() {
    let path = gro_path();
    if !path.is_file() {
        eprintln!(
            "skipping vanilla_anim_roundtrip: {} not present",
            path.display()
        );
        return;
    }

    let file = File::open(&path).expect("open Carnivores_CS_1_00.gro");
    let mut archive = zip::ZipArchive::new(file).expect("read zip archive");

    let run_root = std::env::temp_dir().join(format!(
        "se1_vanilla_anim_rt_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));

    for (idx, entry_name) in TARGETS.iter().enumerate() {
        let mut entry = archive
            .by_name(entry_name)
            .unwrap_or_else(|e| panic!("missing {entry_name}: {e}"));
        let mut raw = Vec::new();
        entry.read_to_end(&mut raw).expect("read entry");

        let orig =
            MdlFile::parse(&raw).unwrap_or_else(|e| panic!("parse original {entry_name}: {e}"));
        assert_eq!(orig.version, MdlVersion::V010, "{entry_name}");

        let bundle_dir = run_root.join(format!("m_{idx}"));
        let _manifest = export_mdl_to_anim_dir(&orig, 0, &bundle_dir)
            .unwrap_or_else(|e| panic!("export {entry_name}: {e}"));

        let reencoded = encode_manifest_to_v10(&bundle_dir.join("manifest.json"), None)
            .unwrap_or_else(|e| panic!("re-encode {entry_name}: {e}"));
        let _ = fs::remove_dir_all(&bundle_dir);

        let redec =
            MdlFile::parse(&reencoded).unwrap_or_else(|e| panic!("re-decode {entry_name}: {e}"));
        assert_eq!(redec.bytes_consumed, reencoded.len(), "{entry_name}");
        assert_eq!(redec.version, MdlVersion::V010, "{entry_name}");
        assert_eq!(redec.vertex_count, orig.vertex_count, "{entry_name}");
        assert_eq!(redec.frame_count, orig.frame_count, "{entry_name}");

        // Animation sequences: names, timings, and frame-index lists.
        assert_eq!(
            redec.anim.animations.len(),
            orig.anim.animations.len(),
            "{entry_name}"
        );
        for (a, b) in orig
            .anim
            .animations
            .iter()
            .zip(redec.anim.animations.iter())
        {
            assert_eq!(a.name, b.name, "{entry_name}");
            assert!(
                (a.secs_per_frame - b.secs_per_frame).abs() <= 1e-6,
                "{entry_name}"
            );
            assert_eq!(a.frame_indices, b.frame_indices, "{entry_name}");
        }

        // Collision boxes & COLI flag.
        assert_eq!(redec.collide_as_cube, orig.collide_as_cube, "{entry_name}");
        assert_eq!(
            redec.collision_boxes.len(),
            orig.collision_boxes.len(),
            "{entry_name}"
        );
        for (a, b) in orig
            .collision_boxes
            .iter()
            .zip(redec.collision_boxes.iter())
        {
            assert_eq!(a.name, b.name, "{entry_name}");
            for axis in 0..3 {
                assert!((a.min[axis] - b.min[axis]).abs() <= 1e-5, "{entry_name}");
                assert!((a.max[axis] - b.max[axis]).abs() <= 1e-5, "{entry_name}");
            }
        }

        // Attachment vertex-index stability & relative placements.
        assert_eq!(
            redec.attachments.len(),
            orig.attachments.len(),
            "{entry_name}"
        );
        for (a, b) in orig.attachments.iter().zip(redec.attachments.iter()) {
            assert_eq!(
                a.center_vertex, b.center_vertex,
                "{entry_name} center_vertex"
            );
            assert_eq!(a.front_vertex, b.front_vertex, "{entry_name} front_vertex");
            assert_eq!(a.up_vertex, b.up_vertex, "{entry_name} up_vertex");
            for axis in 0..3 {
                assert!(
                    (a.position[axis] - b.position[axis]).abs() <= 1e-5,
                    "{entry_name}"
                );
                assert!(
                    (a.angles[axis] - b.angles[axis]).abs() <= 1e-5,
                    "{entry_name}"
                );
            }
        }

        // Multi-surface parity.
        let orig_srfs = &orig.mips[0].surfaces;
        let redec_srfs = &redec.mips[0].surfaces;
        assert_eq!(
            redec_srfs.len(),
            orig_srfs.len(),
            "{entry_name} surface count"
        );
        for (a, b) in orig_srfs.iter().zip(redec_srfs.iter()) {
            assert_eq!(a.name, b.name, "{entry_name} surface name");
            assert_eq!(a.shading_type, b.shading_type, "{entry_name} shading_type");
            assert_eq!(
                a.translucency_type, b.translucency_type,
                "{entry_name} translucency_type"
            );
            assert_eq!(
                a.rendering_flags, b.rendering_flags,
                "{entry_name} rendering_flags"
            );
            assert_eq!(
                a.on_color_mask, b.on_color_mask,
                "{entry_name} on_color_mask"
            );
            assert_eq!(
                a.off_color_mask, b.off_color_mask,
                "{entry_name} off_color_mask"
            );
        }

        // Per-frame AFIN bounding boxes and vertex positions within quantization tolerance.
        let tol: [f32; 3] = std::array::from_fn(|a| {
            0.5 * orig.stretch[a].abs() + 0.5 * redec.stretch[a].abs() + 1e-4
        });
        for f in 0..orig.frame_count as usize {
            let ob = orig.frame_bboxes[f];
            let rb = redec.frame_bboxes[f];
            for (a, &axis_tol) in tol.iter().enumerate() {
                assert!(
                    (ob.min[a] - rb.min[a]).abs() <= axis_tol + 0.01,
                    "{entry_name} frame {f} bbox.min[{a}]: orig={} redec={} tol={}",
                    ob.min[a],
                    rb.min[a],
                    axis_tol
                );
                assert!(
                    (ob.max[a] - rb.max[a]).abs() <= axis_tol + 0.01,
                    "{entry_name} frame {f} bbox.max[{a}]: orig={} redec={} tol={}",
                    ob.max[a],
                    rb.max[a],
                    axis_tol
                );
            }

            let op = orig.frame_positions(f).unwrap();
            let rp = redec.frame_positions(f).unwrap();
            for (vi, (ov, rv)) in op.iter().zip(rp.iter()).enumerate() {
                for (a, &axis_tol) in tol.iter().enumerate() {
                    assert!(
                        (ov[a] - rv[a]).abs() <= axis_tol,
                        "{entry_name} frame {f} vert {vi} axis {a}: orig={} redec={} tol={}",
                        ov[a],
                        rv[a],
                        axis_tol
                    );
                }
            }
        }
    }

    let _ = fs::remove_dir_all(&run_root);
}
