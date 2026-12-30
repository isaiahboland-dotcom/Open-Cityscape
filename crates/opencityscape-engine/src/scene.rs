//! Headless scene extraction: mip-0 brush geometry batches, collision triangles, and model spawns.

use std::collections::HashMap;

use se1_import::wld::{
    brush_owners, compute_polygon_uv, transform_point, triangulate_polygon, EntityTrailer,
    ModelObjectRef, WldFile, BPOF_INVISIBLE, BPOF_PASSABLE, BPOF_PORTAL, ENF_DELETED,
    RT_FIELDBRUSH, RT_MODEL,
};

use crate::collision::CollisionWorld;
use crate::math::Vec3;

/// Interleaved world vertex: position plus raw (unscaled) SE1 brush UV.
#[derive(Debug, Clone, Copy)]
pub struct WorldVertex {
    pub pos: Vec3,
    pub uv: [f32; 2],
}

/// All triangles sharing one base texture (`None` = untextured fallback).
#[derive(Debug, Clone)]
pub struct WorldBatch {
    pub texture: Option<String>,
    pub vertices: Vec<WorldVertex>,
}

/// `.mdl` entity placed in the world.
#[derive(Debug, Clone)]
pub struct ModelSpawn {
    pub entity_id: u32,
    pub class_file: String,
    pub model: ModelObjectRef,
    pub rotation: [f32; 9],
    pub position: Vec3,
    pub health: Option<f32>,
}

pub struct Scene {
    pub batches: Vec<WorldBatch>,
    pub collision: CollisionWorld,
    pub models: Vec<ModelSpawn>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub brush_count: usize,
    pub entity_count: usize,
    pub render_triangles: usize,
    /// World-space center of the first sector that contains geometry.
    pub sector_center: Option<Vec3>,
}

impl Scene {
    pub fn from_wld(wld: &WldFile) -> Self {
        let owners = brush_owners(wld);
        let mut batch_index: HashMap<Option<String>, usize> = HashMap::new();
        let mut batches: Vec<WorldBatch> = Vec::new();
        let mut coll_tris: Vec<[Vec3; 3]> = Vec::new();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut sector_center: Option<Vec3> = None;
        let mut render_triangles = 0usize;

        for (bi, brush) in wld.brushes.iter().enumerate() {
            let Some(mip) = brush.mips.first() else {
                continue;
            };
            let (pos, rot) = match owners.get(&bi) {
                Some(ent) if ent.render_type == RT_FIELDBRUSH => continue,
                Some(ent) => (ent.placement.position, ent.rotation),
                None => ([0.0; 3], [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]),
            };

            for sec in &mip.sectors {
                let world_verts: Vec<Vec3> = sec
                    .vertices
                    .iter()
                    .map(|v| {
                        let w = transform_point(v, rot, pos);
                        [w[0] as f32, w[1] as f32, w[2] as f32]
                    })
                    .collect();
                let mut sector_min = [f32::INFINITY; 3];
                let mut sector_max = [f32::NEG_INFINITY; 3];
                let mut any_poly = false;

                for poly in &sec.polygons {
                    if (poly.flags & BPOF_PORTAL) != 0 {
                        continue;
                    }
                    let tris = triangulate_polygon(sec, poly);
                    if tris.is_empty() {
                        continue;
                    }
                    let plane = if poly.plane_index >= 0 {
                        sec.planes.get(poly.plane_index as usize)
                    } else {
                        None
                    };
                    let layer = &poly.textures[0];
                    let solid = (poly.flags & BPOF_PASSABLE) == 0;
                    let visible = (poly.flags & BPOF_INVISIBLE) == 0
                        && (sec.flags & se1_import::wld::BSCF_INVISIBLE) == 0;

                    for [a, b, c] in tris {
                        let n = world_verts.len();
                        if a >= n || b >= n || c >= n || a == b || b == c || a == c {
                            continue;
                        }
                        let tri = [world_verts[a], world_verts[b], world_verts[c]];
                        if !tri.iter().all(|p| p.iter().all(|v| v.is_finite())) {
                            continue;
                        }
                        any_poly = true;
                        for p in &tri {
                            for i in 0..3 {
                                min[i] = min[i].min(p[i]);
                                max[i] = max[i].max(p[i]);
                                sector_min[i] = sector_min[i].min(p[i]);
                                sector_max[i] = sector_max[i].max(p[i]);
                            }
                        }
                        if solid {
                            coll_tris.push(tri);
                        }
                        if !visible {
                            continue;
                        }
                        let uvs = match plane {
                            Some(pl) => [
                                compute_polygon_uv(&sec.vertices[a], pl, layer),
                                compute_polygon_uv(&sec.vertices[b], pl, layer),
                                compute_polygon_uv(&sec.vertices[c], pl, layer),
                            ],
                            None => [[0.0; 2]; 3],
                        };
                        let key =
                            (!layer.texture_file.is_empty()).then(|| layer.texture_file.clone());
                        let idx = *batch_index.entry(key.clone()).or_insert_with(|| {
                            batches.push(WorldBatch {
                                texture: key,
                                vertices: Vec::new(),
                            });
                            batches.len() - 1
                        });
                        for k in 0..3 {
                            batches[idx].vertices.push(WorldVertex {
                                pos: tri[k],
                                uv: uvs[k],
                            });
                        }
                        render_triangles += 1;
                    }
                }

                if any_poly && sector_center.is_none() {
                    sector_center = Some([
                        (sector_min[0] + sector_max[0]) * 0.5,
                        (sector_min[1] + sector_max[1]) * 0.5,
                        (sector_min[2] + sector_max[2]) * 0.5,
                    ]);
                }
            }
        }

        if !min[0].is_finite() {
            min = [-10.0; 3];
            max = [10.0; 3];
        }

        let mut models = Vec::new();
        let mut entity_count = 0usize;
        for ent in &wld.entities {
            if (ent.flags & ENF_DELETED) != 0 {
                continue;
            }
            entity_count += 1;
            if ent.render_type != RT_MODEL {
                continue;
            }
            let Some(model) = &ent.model else {
                continue;
            };
            if model.model_file.is_empty() || !ent.placement.position.iter().all(|v| v.is_finite())
            {
                continue;
            }
            let health = match &ent.trailer {
                EntityTrailer::Live { health, .. } => Some(*health),
                _ => None,
            };
            models.push(ModelSpawn {
                entity_id: ent.entity_id,
                class_file: ent.class_file.clone(),
                model: model.clone(),
                rotation: ent.rotation,
                position: ent.placement.position,
                health,
            });
        }

        Self {
            batches,
            collision: CollisionWorld::new(coll_tris),
            models,
            bounds_min: min,
            bounds_max: max,
            brush_count: wld.brushes.len(),
            entity_count,
            render_triangles,
            sector_center,
        }
    }

    /// Distinct base texture paths referenced by world batches.
    pub fn texture_paths(&self) -> Vec<String> {
        self.batches
            .iter()
            .filter_map(|b| b.texture.clone())
            .collect()
    }
}
