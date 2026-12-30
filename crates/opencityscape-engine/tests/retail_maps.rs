//! Walk-mode regression tests against local retail maps under `source/installed/`
//! (skipped cleanly when the retail files are absent).

use std::path::Path;

use opencityscape_engine::combat::{cast_ray_actors, Ray};
use opencityscape_engine::math::{normalize, sub};
use opencityscape_engine::scene::Scene;
use opencityscape_engine::sim::settle_and_walk;
use opencityscape_engine::spawn::{resolve_spawn, SpawnSource};
use opencityscape_engine::vfs::Vfs;
use opencityscape_engine::world::LoadedWorld;
use se1_import::wld::WldFile;

fn check_map(name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../source/installed")
        .join(name);
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipping {name}: retail map not present");
        return;
    };
    let wld = WldFile::parse(&bytes).expect("parse wld");
    let scene = Scene::from_wld(&wld);
    assert!(scene.collision.triangle_count() > 0);
    let spawn = resolve_spawn(&wld, scene.sector_center);
    assert!(
        matches!(spawn.source, SpawnSource::PlayerMarker(_)),
        "{name}: expected PlayerMarker spawn, got {:?}",
        spawn.source
    );

    let r = settle_and_walk(&spawn, &scene.collision);
    assert!(r.settled_grounded, "{name}: did not land: {r:?}");
    assert!(
        (r.spawn_y - r.settled_y).abs() < 3.0,
        "{name}: spawn is far above/below the floor: {r:?}"
    );
    assert!(
        r.final_grounded,
        "{name}: not grounded after walking: {r:?}"
    );
    assert!(
        r.min_y > scene.bounds_min[1] - 1.0,
        "{name}: fell out of the world: {r:?}"
    );
    assert!(
        r.walked_distance > 3.0,
        "{name}: blocked immediately: {r:?}"
    );
}

#[test]
fn dm_01_cs_spawn_lands_and_walks() {
    check_map("DM_01_CS.wld");
}

#[test]
fn wilderness_spawn_lands_and_walks() {
    check_map("_1_wilderness.wld");
}

#[test]
fn cityscape_spawn_lands_and_walks() {
    check_map("_2_CityScape.wld");
}

#[test]
fn cityscape_loads_actors_and_weapons_and_hits_dino() {
    let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../source/installed");
    if !data_dir.join("_2_CityScape.wld").is_file() {
        eprintln!("skipping cityscape combat test: retail files not present");
        return;
    }
    let vfs = Vfs::open(&data_dir).expect("open vfs");
    let mut world = LoadedWorld::load(&vfs, "_2_CityScape.wld").expect("load cityscape");
    assert!(
        !world.actors.is_empty(),
        "expected dinosaur actors in _2_CityScape.wld"
    );
    assert!(
        world.weapons.len() >= 3,
        "expected >= 3 retail weapons loaded, got {}",
        world.weapons.len()
    );

    // Check first actor has valid multi-clip mesh parts and raycast hits its world AABB.
    let first_actor = &world.actors[0];
    assert!(
        !first_actor.parts.is_empty(),
        "expected dinosaur actor parts"
    );
    let first_mesh = &world.meshes[first_actor.parts[0].mesh];
    assert!(
        first_mesh.clips.len() >= 4,
        "expected multi-clip dinosaur mesh, got {} clips",
        first_mesh.clips.len()
    );

    let center = first_actor.world_center();
    let origin = [center[0], center[1], center[2] + 10.0];
    let dir = normalize(sub(center, origin));
    let targets = vec![(0usize, first_actor.world_aabb())];
    let hit = cast_ray_actors(Ray { origin, dir }, 50.0, &targets);
    assert!(
        matches!(hit, Some((0, d)) if d > 0.0 && d < 20.0),
        "expected ray to hit first dinosaur AABB, got {hit:?}"
    );

    let hp_before = world.actors[0].health;
    world.actors[0].apply_damage(25.0);
    assert!(
        world.actors[0].health < hp_before,
        "expected damage to reduce health"
    );
}
