//! Headless player simulation helpers (used by `--dry-run` and retail-map regression tests).

use crate::collision::CollisionWorld;
use crate::player::{MoveInput, Player};
use crate::spawn::SpawnPoint;

const DT: f32 = 1.0 / 60.0;

/// Creates a walking player at the spawn point, lifted slightly so spawn markers resting exactly on
/// a floor start free of penetration.
pub fn spawn_player(spawn: &SpawnPoint) -> Player {
    let mut p = spawn.position;
    p[1] += 0.05;
    Player::new(p, spawn.heading_deg)
}

pub fn simulate(player: &mut Player, world: &CollisionWorld, input: MoveInput, steps: usize) {
    for _ in 0..steps {
        player.update(DT, input, world);
    }
}

/// Outcome of a headless settle-and-walk run.
#[derive(Debug, Clone)]
pub struct WalkReport {
    pub spawn_y: f32,
    pub settled_y: f32,
    pub settled_grounded: bool,
    pub final_y: f32,
    pub final_grounded: bool,
    pub min_y: f32,
    pub walked_distance: f32,
}

/// Drops the player from the spawn point for 5 s, then walks forward for 3 s.
pub fn settle_and_walk(spawn: &SpawnPoint, world: &CollisionWorld) -> WalkReport {
    let mut p = spawn_player(spawn);
    let spawn_y = p.pos[1];
    let mut min_y = p.pos[1];
    for _ in 0..300 {
        p.update(DT, MoveInput::default(), world);
        min_y = min_y.min(p.pos[1]);
    }
    let (settled_y, settled_grounded) = (p.pos[1], p.grounded);
    let before = p.pos;
    let input = MoveInput {
        forward: 1.0,
        ..Default::default()
    };
    for _ in 0..180 {
        p.update(DT, input, world);
        min_y = min_y.min(p.pos[1]);
    }
    let dx = p.pos[0] - before[0];
    let dz = p.pos[2] - before[2];
    WalkReport {
        spawn_y,
        settled_y,
        settled_grounded,
        final_y: p.pos[1],
        final_grounded: p.grounded,
        min_y,
        walked_distance: (dx * dx + dz * dz).sqrt(),
    }
}
