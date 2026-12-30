//! Dinosaur actor state machine, animation clip selection, collision grounding, and combat hooks.

use crate::collision::{resolve_capsule, Capsule, CollisionWorld};
use crate::combat::Aabb;
use crate::math::{forward_from_angles, model_matrix, Mat4, Vec3};

pub const DINO_CLIPS: &[&str] = &["IDLE", "WALK", "RUN", "ATK_CLOSE", "PAIN", "DIE_BYHUMAN"];
pub const DEFAULT_DINO_HEALTH: f32 = 100.0;

const AGGRO_RANGE: f32 = 28.0;
const DEAGGRO_RANGE: f32 = 40.0;
const ATTACK_RANGE: f32 = 2.8;
const CHASE_SPEED: f32 = 4.2;
const PATROL_SPEED: f32 = 1.4;
const TURN_SPEED_DEG: f32 = 180.0;
const ATTACK_DAMAGE: f32 = 12.0;
const ATTACK_INTERVAL: f32 = 1.1;
const PAIN_DURATION: f32 = 0.5;
const GRAVITY: f32 = 18.0;
const MIN_GROUND_NY: f32 = 0.64;
const DINO_CAPSULE: Capsule = Capsule {
    radius: 0.6,
    height: 1.8,
};

/// Returns `true` when `class_file` refers to `dinosaur.ecl` (case-insensitive basename check,
/// supporting both `/` and `\` path separators).
pub fn is_dinosaur_class(class_file: &str) -> bool {
    let base = class_file.rsplit(['/', '\\']).next().unwrap_or(class_file);
    base.eq_ignore_ascii_case("dinosaur.ecl")
}

/// Extracts a readable species name from a dinosaur model path.
pub fn dino_display_name(model_path: &str) -> String {
    let lower = model_path.to_ascii_lowercase();
    if lower.contains("coelo") {
        "Coelophysis"
    } else if lower.contains("ovi") {
        "Oviraptor"
    } else if lower.contains("nano") {
        "Nanotyrannous"
    } else if lower.contains("juve") {
        "Juve Sucho"
    } else if lower.contains("sucho") {
        "Suchomimus"
    } else if lower.contains("gigan") {
        "Giganotosaurus"
    } else {
        "Dinosaur"
    }
    .to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DinoState {
    Idle,
    Patrol,
    Chase,
    Attack,
    Pain,
    Dead,
}

#[derive(Debug, Clone)]
pub struct ActorPart {
    pub mesh: usize,
    pub texture: Option<String>,
    pub clip_indices: [usize; 6],
}

#[derive(Debug, Clone)]
pub struct DinoActor {
    pub entity_id: u32,
    pub name: String,
    pub pos: Vec3,
    pub heading_deg: f32,
    pub stretch: Vec3,
    pub vel_y: f32,
    pub grounded: bool,
    pub health: f32,
    pub max_health: f32,
    pub state: DinoState,
    pub anim_time: f32,
    pub attack_cooldown: f32,
    pub patrol_timer: f32,
    pub patrol_heading_deg: f32,
    pub local_min: Vec3,
    pub local_max: Vec3,
    pub world_radius: f32,
    pub parts: Vec<ActorPart>,
}

impl DinoActor {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        entity_id: u32,
        name: String,
        pos: Vec3,
        heading_deg: f32,
        stretch: Vec3,
        raw_health: Option<f32>,
        local_min: Vec3,
        local_max: Vec3,
        world_radius: f32,
        parts: Vec<ActorPart>,
    ) -> Self {
        let health = match raw_health {
            Some(h) if h.is_finite() && h > 0.0 => h,
            _ => DEFAULT_DINO_HEALTH,
        };
        Self {
            entity_id,
            name,
            pos,
            heading_deg,
            stretch,
            vel_y: 0.0,
            grounded: false,
            health,
            max_health: health,
            state: DinoState::Idle,
            anim_time: 0.0,
            attack_cooldown: 0.0,
            patrol_timer: 1.5 + (entity_id % 5) as f32 * 0.6,
            patrol_heading_deg: heading_deg,
            local_min,
            local_max,
            world_radius,
            parts,
        }
    }

    pub fn is_alive(&self) -> bool {
        self.state != DinoState::Dead
    }

    /// Returns `(clip_slot_index_into_DINO_CLIPS, looping)` for the current AI state.
    pub fn clip_slot_and_looping(&self) -> (usize, bool) {
        match self.state {
            DinoState::Idle => (0, true),
            DinoState::Patrol => (1, true),
            DinoState::Chase => (2, true),
            DinoState::Attack => (3, true),
            DinoState::Pain => (4, false),
            DinoState::Dead => (5, false),
        }
    }

    pub fn model_matrix(&self) -> Mat4 {
        model_matrix(
            se1_import::wld::angles_to_rotation_matrix([self.heading_deg, 0.0, 0.0]),
            self.stretch,
            self.pos,
        )
    }

    pub fn world_aabb(&self) -> Aabb {
        let sx = self.stretch[0].abs();
        let sy = self.stretch[1].abs();
        let sz = self.stretch[2].abs();
        let rx = (self.local_min[0].abs().max(self.local_max[0].abs()) * sx)
            .max(self.local_min[2].abs().max(self.local_max[2].abs()) * sz)
            .max(0.6);
        let y0 = self.pos[1] + (self.local_min[1] * sy).min(0.0);
        let y1 = (self.pos[1] + self.local_max[1] * sy).max(y0 + 1.2);
        Aabb {
            min: [self.pos[0] - rx, y0, self.pos[2] - rx],
            max: [self.pos[0] + rx, y1, self.pos[2] + rx],
        }
    }

    pub fn world_center(&self) -> Vec3 {
        let aabb = self.world_aabb();
        [
            0.5 * (aabb.min[0] + aabb.max[0]),
            0.5 * (aabb.min[1] + aabb.max[1]),
            0.5 * (aabb.min[2] + aabb.max[2]),
        ]
    }

    /// Applies damage to the actor. Returns `true` if this hit killed the actor.
    pub fn apply_damage(&mut self, damage: f32) -> bool {
        if self.state == DinoState::Dead {
            return false;
        }
        self.health -= damage;
        if self.health <= 0.0 {
            self.health = 0.0;
            self.state = DinoState::Dead;
            self.anim_time = 0.0;
            true
        } else {
            self.state = DinoState::Pain;
            self.anim_time = 0.0;
            false
        }
    }

    /// Advances AI, animation timer, and capsule collision by `dt`. Returns melee damage dealt to
    /// the player on this tick.
    pub fn update(
        &mut self,
        dt: f32,
        player_pos: Vec3,
        player_alive: bool,
        player_noclip: bool,
        collision: &CollisionWorld,
    ) -> f32 {
        let dt = dt.clamp(0.0, 0.05);
        self.anim_time += dt;
        if self.state == DinoState::Dead {
            return 0.0;
        }

        let dx = player_pos[0] - self.pos[0];
        let dy = player_pos[1] - self.pos[1];
        let dz = player_pos[2] - self.pos[2];
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let can_target = player_alive && !player_noclip;
        let target_heading = (-dx).atan2(-dz).to_degrees().rem_euclid(360.0);

        match self.state {
            DinoState::Pain => {
                self.step_physics(dt, 0.0, 0.0, collision);
                if self.anim_time >= PAIN_DURATION {
                    self.state = if can_target && dist <= DEAGGRO_RANGE {
                        DinoState::Chase
                    } else {
                        DinoState::Idle
                    };
                    self.anim_time = 0.0;
                }
            }
            DinoState::Idle | DinoState::Patrol => {
                if can_target && dist <= AGGRO_RANGE {
                    self.state = DinoState::Chase;
                    self.anim_time = 0.0;
                    self.step_physics(dt, 0.0, 0.0, collision);
                } else {
                    self.patrol_timer -= dt;
                    if self.patrol_timer <= 0.0 {
                        self.patrol_timer = 3.0;
                        if self.state == DinoState::Idle {
                            self.state = DinoState::Patrol;
                            self.patrol_heading_deg =
                                (self.patrol_heading_deg + 73.0).rem_euclid(360.0);
                        } else {
                            self.state = DinoState::Idle;
                        }
                        self.anim_time = 0.0;
                    }
                    if self.state == DinoState::Patrol {
                        self.turn_toward(self.patrol_heading_deg, dt);
                        let fwd = forward_from_angles(self.heading_deg, 0.0);
                        self.step_physics(
                            dt,
                            fwd[0] * PATROL_SPEED,
                            fwd[2] * PATROL_SPEED,
                            collision,
                        );
                    } else {
                        self.step_physics(dt, 0.0, 0.0, collision);
                    }
                }
            }
            DinoState::Chase => {
                if !can_target || dist > DEAGGRO_RANGE {
                    self.state = DinoState::Idle;
                    self.anim_time = 0.0;
                    self.step_physics(dt, 0.0, 0.0, collision);
                } else if dist <= ATTACK_RANGE {
                    self.state = DinoState::Attack;
                    self.anim_time = 0.0;
                    self.attack_cooldown = 0.35;
                    self.step_physics(dt, 0.0, 0.0, collision);
                } else {
                    self.turn_toward(target_heading, dt);
                    let fwd = forward_from_angles(self.heading_deg, 0.0);
                    self.step_physics(dt, fwd[0] * CHASE_SPEED, fwd[2] * CHASE_SPEED, collision);
                }
            }
            DinoState::Attack => {
                self.turn_toward(target_heading, dt);
                self.step_physics(dt, 0.0, 0.0, collision);
                if !can_target || dist > ATTACK_RANGE * 1.35 {
                    self.state = if can_target {
                        DinoState::Chase
                    } else {
                        DinoState::Idle
                    };
                    self.anim_time = 0.0;
                } else {
                    self.attack_cooldown -= dt;
                    if self.attack_cooldown <= 0.0 {
                        self.attack_cooldown = ATTACK_INTERVAL;
                        return ATTACK_DAMAGE;
                    }
                }
            }
            DinoState::Dead => {}
        }

        0.0
    }

    fn turn_toward(&mut self, target_deg: f32, dt: f32) {
        let delta = ((target_deg - self.heading_deg + 540.0).rem_euclid(360.0)) - 180.0;
        let max_step = TURN_SPEED_DEG * dt;
        self.heading_deg = (self.heading_deg + delta.clamp(-max_step, max_step)).rem_euclid(360.0);
    }

    fn step_physics(&mut self, dt: f32, move_x: f32, move_z: f32, collision: &CollisionWorld) {
        self.vel_y = (self.vel_y - GRAVITY * dt).max(-40.0);
        let next_pos = [
            self.pos[0] + move_x * dt,
            self.pos[1] + self.vel_y * dt,
            self.pos[2] + move_z * dt,
        ];
        let (resolved, contacts) = resolve_capsule(collision, DINO_CAPSULE, next_pos);
        self.pos = resolved;
        self.grounded = contacts.grounded(MIN_GROUND_NY);
        if self.grounded && self.vel_y < 0.0 {
            self.vel_y = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::test_floor;

    fn make_actor(pos: Vec3, health: Option<f32>) -> DinoActor {
        DinoActor::new(
            1,
            "Coelophysis".to_string(),
            pos,
            0.0,
            [1.0, 1.0, 1.0],
            health,
            [-0.5, 0.0, -0.5],
            [0.5, 1.5, 0.5],
            1.0,
            Vec::new(),
        )
    }

    #[test]
    fn idle_aggros_unless_player_noclip() {
        let floor = test_floor(100.0, 0.0);
        let mut dino = make_actor([0.0, 0.0, 0.0], None);

        // Player inside aggro range but noclip keeps dino Idle.
        dino.update(0.02, [0.0, 0.0, -10.0], true, true, &floor);
        assert_eq!(dino.state, DinoState::Idle);

        // Disabling noclip triggers aggro.
        dino.update(0.02, [0.0, 0.0, -10.0], true, false, &floor);
        assert_eq!(dino.state, DinoState::Chase);
    }

    #[test]
    fn chase_closes_distance_grounded_then_attacks_for_damage() {
        let floor = test_floor(100.0, 0.0);
        let mut dino = make_actor([0.0, 0.0, 0.0], None);
        let player = [0.0, 0.0, -6.0];

        // First tick enters Chase.
        dino.update(0.05, player, true, false, &floor);
        assert_eq!(dino.state, DinoState::Chase);

        let start_dist = (player[2] - dino.pos[2]).abs();
        let mut total_damage = 0.0;
        let mut entered_attack = false;
        for _ in 0..80 {
            let dmg = dino.update(0.05, player, true, false, &floor);
            assert!(dino.grounded, "dino should stay grounded on test floor");
            total_damage += dmg;
            if dino.state == DinoState::Attack {
                entered_attack = true;
            }
        }

        let end_dist = (player[2] - dino.pos[2]).abs();
        assert!(end_dist < start_dist, "expected dino to move closer");
        assert!(entered_attack, "expected dino to enter Attack state");
        assert!(total_damage > 0.0, "expected Attack state to deal damage");
    }

    #[test]
    fn non_lethal_hit_enters_pain_then_recovers_to_chase() {
        let floor = test_floor(100.0, 0.0);
        let mut dino = make_actor([0.0, 0.0, 0.0], Some(100.0));
        let killed = dino.apply_damage(25.0);
        assert!(!killed);
        assert_eq!(dino.state, DinoState::Pain);
        assert_eq!(dino.health, 75.0);
        assert_eq!(dino.clip_slot_and_looping(), (4, false));

        for _ in 0..12 {
            dino.update(0.05, [0.0, 0.0, -10.0], true, false, &floor);
        }
        assert_eq!(dino.state, DinoState::Chase);
    }

    #[test]
    fn lethal_hit_enters_dead_stops_movement_and_deals_no_damage() {
        let floor = test_floor(100.0, 0.0);
        let mut dino = make_actor([0.0, 0.0, 0.0], Some(40.0));
        let killed = dino.apply_damage(50.0);
        assert!(killed);
        assert!(!dino.is_alive());
        assert_eq!(dino.state, DinoState::Dead);
        assert_eq!(dino.health, 0.0);
        assert_eq!(dino.clip_slot_and_looping(), (5, false));

        // Additional hits on a dead actor return false.
        assert!(!dino.apply_damage(10.0));

        let pos_before = dino.pos;
        for _ in 0..20 {
            let dmg = dino.update(0.05, [0.0, 0.0, -1.0], true, false, &floor);
            assert_eq!(dmg, 0.0);
            assert_eq!(dino.pos, pos_before);
        }
    }

    #[test]
    fn invalid_health_falls_back_to_default() {
        for raw in [
            None,
            Some(0.0),
            Some(-10.0),
            Some(f32::NAN),
            Some(f32::INFINITY),
        ] {
            let dino = make_actor([0.0, 0.0, 0.0], raw);
            assert_eq!(dino.health, DEFAULT_DINO_HEALTH);
            assert_eq!(dino.max_health, DEFAULT_DINO_HEALTH);
        }
        let valid = make_actor([0.0, 0.0, 0.0], Some(150.0));
        assert_eq!(valid.health, 150.0);
        assert_eq!(valid.max_health, 150.0);
    }

    #[test]
    fn class_and_display_name_helpers() {
        assert!(is_dinosaur_class("Classes/Dinosaur.ecl"));
        assert!(is_dinosaur_class(r"Classes\DINOSAUR.ECL"));
        assert!(is_dinosaur_class("dinosaur.ecl"));
        assert!(!is_dinosaur_class("Classes/Player.ecl"));

        assert_eq!(
            dino_display_name(r"Models\Coelo\Coelophysis.mdl"),
            "Coelophysis"
        );
        assert_eq!(dino_display_name("models/OVI/oviraptor.mdl"), "Oviraptor");
        assert_eq!(dino_display_name("Models/Nano.mdl"), "Nanotyrannous");
        assert_eq!(dino_display_name("Models/JuveSucho.mdl"), "Juve Sucho");
        assert_eq!(dino_display_name("Models/Sucho.mdl"), "Suchomimus");
        assert_eq!(dino_display_name("Models/Giganoto.mdl"), "Giganotosaurus");
        assert_eq!(dino_display_name("Models/Unknown.mdl"), "Dinosaur");
    }
}
