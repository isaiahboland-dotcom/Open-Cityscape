//! Loads a `.wld` map and resolves every texture and model it references through the VFS.

use std::collections::HashMap;
use std::path::Path;

use se1_import::mdl::MdlFile;
use se1_import::wld::{ModelObjectRef, WldFile};

use crate::actor::{dino_display_name, is_dinosaur_class, ActorPart, DinoActor, DINO_CLIPS};
use crate::assets::{
    build_model_mesh, build_multi_clip_mesh, load_texture, model_texture_path, ModelMesh,
    TextureImage,
};
use crate::math::{model_matrix, transform_point, Mat4, Vec3};
use crate::scene::Scene;
use crate::spawn::{resolve_spawn, SpawnPoint};
use crate::vfs::{normalize_key, Vfs};
use crate::weapon::{LoadedWeapon, RETAIL_WEAPONS, WEAPON_CLIPS};

/// One placed, animated model.
#[derive(Debug, Clone)]
pub struct ModelInstance {
    pub mesh: usize,
    pub texture: Option<String>,
    pub matrix: Mat4,
    pub world_center: Vec3,
    pub world_radius: f32,
    /// Per-instance animation time offset so identical models do not animate in lockstep.
    pub phase: f32,
}

pub struct LoadedWorld {
    pub map_name: String,
    /// Sky/background clear color from the world state (`0xRRGGBBAA` unpacked to RGB).
    pub clear_color: [f32; 3],
    pub scene: Scene,
    pub spawn: SpawnPoint,
    pub textures: HashMap<String, TextureImage>,
    pub texture_requested: usize,
    pub meshes: Vec<ModelMesh>,
    pub instances: Vec<ModelInstance>,
    pub actors: Vec<DinoActor>,
    pub weapons: Vec<LoadedWeapon>,
    pub model_requested: usize,
    pub model_failed: usize,
}

fn collect_attachments<'a>(model: &'a ModelObjectRef, out: &mut Vec<&'a ModelObjectRef>) {
    for att in &model.attachments {
        if !att.model.model_file.is_empty() {
            out.push(&att.model);
        }
        collect_attachments(&att.model, out);
    }
}

/// Reads a map from disk if `map` is an existing path, otherwise looks it up in the VFS.
pub fn read_map_bytes(vfs: &Vfs, map: &str) -> Result<Vec<u8>, String> {
    let p = Path::new(map);
    if p.is_file() {
        return std::fs::read(p).map_err(|e| format!("read {map}: {e}"));
    }
    vfs.read(map)
        .or_else(|| vfs.read(&format!("Worlds/{map}")))
        .ok_or_else(|| format!("map not found on disk or in the VFS: {map}"))
}

impl LoadedWorld {
    pub fn load(vfs: &Vfs, map: &str) -> Result<Self, String> {
        let bytes = read_map_bytes(vfs, map)?;
        let wld = WldFile::parse(&bytes).map_err(|e| format!("parse {map}: {e}"))?;
        let map_name = Path::new(map)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| map.to_string());
        Ok(Self::from_wld(vfs, &wld, map_name))
    }

    pub fn from_wld(vfs: &Vfs, wld: &WldFile, map_name: String) -> Self {
        let scene = Scene::from_wld(wld);
        let spawn = resolve_spawn(wld, scene.sector_center);

        let mut textures: HashMap<String, TextureImage> = HashMap::new();
        let mut requested: HashMap<String, ()> = HashMap::new();
        let mut request = |vfs: &Vfs, path: &str, textures: &mut HashMap<String, TextureImage>| {
            if requested.insert(normalize_key(path), ()).is_none() {
                if let Some(img) = load_texture(vfs, path) {
                    textures.insert(normalize_key(path), img);
                }
            }
        };
        for path in scene.texture_paths() {
            request(vfs, &path, &mut textures);
        }

        let mut mesh_index: HashMap<(String, i32, bool), Option<usize>> = HashMap::new();
        let mut parsed: HashMap<String, Option<MdlFile>> = HashMap::new();
        let mut meshes: Vec<ModelMesh> = Vec::new();
        let mut instances: Vec<ModelInstance> = Vec::new();
        let mut actors: Vec<DinoActor> = Vec::new();
        let mut weapons: Vec<LoadedWeapon> = Vec::new();
        let mut model_failed = 0usize;

        for spawn_ent in &scene.models {
            let model = &spawn_ent.model;
            let stretch = if model
                .stretch
                .iter()
                .all(|s| s.is_finite() && s.abs() > 1e-6)
            {
                model.stretch
            } else {
                [1.0; 3]
            };

            if is_dinosaur_class(&spawn_ent.class_file) {
                let mut part_models = Vec::new();
                collect_attachments(model, &mut part_models);
                if part_models.is_empty() {
                    part_models.push(model);
                }

                let mut parts: Vec<ActorPart> = Vec::new();
                for part_model in &part_models {
                    let mkey = normalize_key(&part_model.model_file);
                    let slot = *mesh_index
                        .entry((mkey.clone(), 0, true))
                        .or_insert_with(|| {
                            let mdl = parsed.entry(mkey.clone()).or_insert_with(|| {
                                vfs.read(&part_model.model_file)
                                    .and_then(|b| MdlFile::parse(&b).ok())
                            });
                            let mesh = mdl
                                .as_ref()
                                .and_then(|m| build_multi_clip_mesh(m, DINO_CLIPS))?;
                            meshes.push(mesh);
                            Some(meshes.len() - 1)
                        });
                    let Some(mesh_idx) = slot else {
                        continue;
                    };
                    let texture = model_texture_path(vfs, part_model);
                    if let Some(t) = &texture {
                        request(vfs, t, &mut textures);
                    }
                    let mesh = &meshes[mesh_idx];
                    let mut clip_indices = [0usize; 6];
                    for (i, &clip_name) in DINO_CLIPS.iter().enumerate() {
                        clip_indices[i] = mesh.find_clip(clip_name).unwrap_or(0);
                    }
                    parts.push(ActorPart {
                        mesh: mesh_idx,
                        texture,
                        clip_indices,
                    });
                }

                if !parts.is_empty() {
                    let mesh = &meshes[parts[0].mesh];
                    let max_stretch = stretch.iter().fold(0.0f32, |a, s| a.max(s.abs()));
                    let mut name = dino_display_name(&part_models[0].model_file);
                    if name == "Dinosaur" {
                        name = dino_display_name(&spawn_ent.model.model_file);
                    }
                    let heading_deg = spawn_ent.rotation[2]
                        .atan2(spawn_ent.rotation[8])
                        .to_degrees()
                        .rem_euclid(360.0);
                    actors.push(DinoActor::new(
                        spawn_ent.entity_id,
                        name,
                        spawn_ent.position,
                        heading_deg,
                        stretch,
                        spawn_ent.health,
                        mesh.bounds_min,
                        mesh.bounds_max,
                        mesh.radius * max_stretch,
                        parts,
                    ));
                } else {
                    model_failed += 1;
                }
                continue;
            }

            let mkey = normalize_key(&model.model_file);
            let anim = model.anim.current_anim;
            let slot = *mesh_index
                .entry((mkey.clone(), anim, false))
                .or_insert_with(|| {
                    let mdl = parsed.entry(mkey.clone()).or_insert_with(|| {
                        vfs.read(&model.model_file)
                            .and_then(|b| MdlFile::parse(&b).ok())
                    });
                    let mesh = mdl.as_ref().and_then(|m| build_model_mesh(m, anim))?;
                    meshes.push(mesh);
                    Some(meshes.len() - 1)
                });
            let Some(mesh_idx) = slot else {
                model_failed += 1;
                continue;
            };
            let texture = model_texture_path(vfs, model);
            if let Some(t) = &texture {
                request(vfs, t, &mut textures);
            }
            let matrix = model_matrix(spawn_ent.rotation, stretch, spawn_ent.position);
            let mesh = &meshes[mesh_idx];
            let max_stretch = stretch.iter().fold(0.0f32, |a, s| a.max(s.abs()));
            instances.push(ModelInstance {
                mesh: mesh_idx,
                texture,
                matrix,
                world_center: transform_point(&matrix, mesh.center),
                world_radius: mesh.radius * max_stretch,
                phase: (spawn_ent.entity_id % 97) as f32 * 0.137,
            });
        }

        for (spec_idx, spec) in RETAIL_WEAPONS.iter().enumerate() {
            let mkey = normalize_key(spec.mdl_path);
            let slot = *mesh_index
                .entry((mkey.clone(), 0, true))
                .or_insert_with(|| {
                    let mdl = parsed.entry(mkey.clone()).or_insert_with(|| {
                        vfs.read(spec.mdl_path)
                            .and_then(|b| MdlFile::parse(&b).ok())
                    });
                    let mesh = mdl
                        .as_ref()
                        .and_then(|m| build_multi_clip_mesh(m, WEAPON_CLIPS))?;
                    meshes.push(mesh);
                    Some(meshes.len() - 1)
                });
            let Some(mesh_idx) = slot else {
                continue;
            };
            let texture = if vfs.contains(spec.tex_path) {
                request(vfs, spec.tex_path, &mut textures);
                Some(spec.tex_path.to_string())
            } else if let Some((stem, _)) = spec.mdl_path.rsplit_once('.') {
                let sibling = format!("{stem}.tex");
                if vfs.contains(&sibling) {
                    request(vfs, &sibling, &mut textures);
                    Some(sibling)
                } else {
                    None
                }
            } else {
                None
            };
            let mesh = &meshes[mesh_idx];
            let mut clip_indices = [0usize; 4];
            let mut clip_durations = [0.3f32; 4];
            for (i, &clip_name) in WEAPON_CLIPS.iter().enumerate() {
                if let Some(ci) = mesh.find_clip(clip_name) {
                    clip_indices[i] = ci;
                    let clip = &mesh.clips[ci];
                    clip_durations[i] =
                        (clip.step_count.max(1) as f32) * clip.secs_per_frame.max(0.05);
                }
            }
            weapons.push(LoadedWeapon {
                spec_index: spec_idx,
                mesh: mesh_idx,
                texture,
                clip_indices,
                clip_durations,
            });
        }

        let texture_requested = requested.len();
        let bg = wld.background_color;
        let mut clear_color = [
            ((bg >> 24) & 0xFF) as f32 / 255.0,
            ((bg >> 16) & 0xFF) as f32 / 255.0,
            ((bg >> 8) & 0xFF) as f32 / 255.0,
        ];
        if clear_color.iter().all(|c| *c < 0.02) {
            clear_color = [0.35, 0.45, 0.60];
        }
        Self {
            map_name,
            clear_color,
            scene,
            spawn,
            textures,
            texture_requested,
            meshes,
            model_requested: instances.len() + actors.len() + model_failed,
            model_failed,
            instances,
            actors,
            weapons,
        }
    }
}
