//! First-person player controller: noclip free-fly and walk mode with gravity and collision.

use crate::collision::{resolve_capsule, Capsule, CollisionWorld};
use crate::math::{add, cross, forward_from_angles, normalize, scale, Vec3};

pub const CAPSULE: Capsule = Capsule {
    radius: 0.4,
    height: 1.8,
};
pub const EYE_HEIGHT: f32 = 1.62;
const GRAVITY: f32 = 18.0;
const JUMP_SPEED: f32 = 6.0;
const WALK_SPEED: f32 = 5.0;
const SPRINT_SPEED: f32 = 9.0;
const NOCLIP_SPEED: f32 = 12.0;
const NOCLIP_SPRINT: f32 = 40.0;
const STEP_HEIGHT: f32 = 0.45;
const STEP_PROBE: f32 = 0.3;
const MIN_GROUND_NY: f32 = 0.64;
const MAX_SUBSTEP: f32 = 0.15;
const MAX_DT: f32 = 0.05;
const MAX_FALL_SPEED: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveMode {
    Walk,
    Noclip,
}

impl MoveMode {
    pub fn label(self) -> &'static str {
        match self {
            MoveMode::Walk => "Walk (Collision + Gravity)",
            MoveMode::Noclip => "Noclip (Free-Fly)",
        }
    }
}

/// Per-frame movement intent.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveInput {
    /// `+1` forward, `-1` backward.
    pub forward: f32,
    /// `+1` right, `-1` left.
    pub strafe: f32,
    pub sprint: bool,
    pub jump: bool,
    /// Noclip descent (Ctrl).
    pub descend: bool,
}

#[derive(Debug, Clone)]
pub struct Player {
    /// Feet position.
    pub pos: Vec3,
    pub vel: Vec3,
    pub heading: f32,
    pub pitch: f32,
    pub mode: MoveMode,
    pub grounded: bool,
}

impl Player {
    pub fn new(pos: Vec3, heading: f32) -> Self {
        Self {
            pos,
            vel: [0.0; 3],
            heading,
            pitch: 0.0,
            mode: MoveMode::Walk,
            grounded: false,
        }
    }

    pub fn eye(&self) -> Vec3 {
        [self.pos[0], self.pos[1] + EYE_HEIGHT, self.pos[2]]
    }

    pub fn forward(&self) -> Vec3 {
        forward_from_angles(self.heading, self.pitch)
    }

    pub fn toggle_mode(&mut self) {
        self.mode = match self.mode {
            MoveMode::Walk => MoveMode::Noclip,
            MoveMode::Noclip => MoveMode::Walk,
        };
        self.vel = [0.0; 3];
    }

    /// Applies mouse deltas in pixels.
    pub fn look(&mut self, dx: f32, dy: f32, sensitivity_deg: f32) {
        self.heading = (self.heading - dx * sensitivity_deg).rem_euclid(360.0);
        self.pitch = (self.pitch - dy * sensitivity_deg).clamp(-89.0, 89.0);
    }

    fn horizontal_basis(&self) -> (Vec3, Vec3) {
        let f = normalize(forward_from_angles(self.heading, 0.0));
        let r = normalize(cross(f, [0.0, 1.0, 0.0]));
        (f, r)
    }

    pub fn update(&mut self, dt: f32, input: MoveInput, world: &CollisionWorld) {
        let dt = dt.clamp(0.0, MAX_DT);
        if dt == 0.0 {
            return;
        }
        match self.mode {
            MoveMode::Noclip => self.update_noclip(dt, input),
            MoveMode::Walk => self.update_walk(dt, input, world),
        }
    }

    fn update_noclip(&mut self, dt: f32, input: MoveInput) {
        let f = self.forward();
        let r = normalize(cross(f, [0.0, 1.0, 0.0]));
        let mut dir = add(scale(f, input.forward), scale(r, input.strafe));
        if input.jump {
            dir[1] += 1.0;
        }
        if input.descend {
            dir[1] -= 1.0;
        }
        let speed = if input.sprint {
            NOCLIP_SPRINT
        } else {
            NOCLIP_SPEED
        };
        self.pos = add(self.pos, scale(dir, speed * dt));
        self.grounded = false;
    }

    fn update_walk(&mut self, dt: f32, input: MoveInput, world: &CollisionWorld) {
        let (f, r) = self.horizontal_basis();
        let wish = add(scale(f, input.forward), scale(r, input.strafe));
        let wish = if wish[0] * wish[0] + wish[2] * wish[2] > 1.0 {
            normalize(wish)
        } else {
            wish
        };
        let speed = if input.sprint {
            SPRINT_SPEED
        } else {
            WALK_SPEED
        };
        let accel = if self.grounded { 12.0 } else { 2.5 };
        let k = (accel * dt).min(1.0);
        self.vel[0] += (wish[0] * speed - self.vel[0]) * k;
        self.vel[2] += (wish[2] * speed - self.vel[2]) * k;

        if self.grounded && input.jump {
            self.vel[1] = JUMP_SPEED;
            self.grounded = false;
        }
        self.vel[1] = (self.vel[1] - GRAVITY * dt).max(-MAX_FALL_SPEED);

        let disp = scale(self.vel, dt);
        let len = (disp[0] * disp[0] + disp[1] * disp[1] + disp[2] * disp[2]).sqrt();
        let steps = ((len / MAX_SUBSTEP).ceil() as usize).clamp(1, 64);
        let sub = scale(disp, 1.0 / steps as f32);
        let mut grounded = false;
        for _ in 0..steps {
            grounded |= self.substep(sub, world);
        }
        self.grounded = grounded;
    }

    /// Moves by `d`, resolves penetration, slides velocity, and tries a step-up when blocked.
    /// Returns whether a walkable floor was touched.
    fn substep(&mut self, d: Vec3, world: &CollisionWorld) -> bool {
        let start = self.pos;
        let (p, contacts) = resolve_capsule(world, CAPSULE, add(start, d));
        let mut pos = p;
        let mut grounded = contacts.grounded(MIN_GROUND_NY) && self.vel[1] <= 0.5;
        let mut blocked_horizontally = false;
        for n in &contacts.normals {
            let vn = self.vel[0] * n[0] + self.vel[1] * n[1] + self.vel[2] * n[2];
            if vn < 0.0 {
                for (v, &ni) in self.vel.iter_mut().zip(n.iter()) {
                    *v -= ni * vn;
                }
            }
            if n[1].abs() < 0.3 {
                blocked_horizontally = true;
            }
        }

        let horizontal = d[0] * d[0] + d[2] * d[2] > 1e-10;
        if blocked_horizontally && (grounded || self.grounded) && horizontal {
            // Probe far enough ahead to clear the ledge edge, not just this substep's distance.
            let hl = (d[0] * d[0] + d[2] * d[2]).sqrt();
            let k = STEP_PROBE.max(hl) / hl;
            let up = [
                start[0] + d[0] * k,
                start[1] + STEP_HEIGHT,
                start[2] + d[2] * k,
            ];
            let (up_resolved, up_contacts) = resolve_capsule(world, CAPSULE, up);
            if up_contacts.pushed < 1e-3 {
                let down = [up_resolved[0], up_resolved[1] - STEP_HEIGHT, up_resolved[2]];
                let (landed, land_contacts) = resolve_capsule(world, CAPSULE, down);
                let gained = landed[1] - start[1];
                let hx = landed[0] - start[0];
                let hz = landed[2] - start[2];
                let slid_x = pos[0] - start[0];
                let slid_z = pos[2] - start[2];
                if land_contacts.grounded(MIN_GROUND_NY)
                    && gained > 0.02
                    && hx * hx + hz * hz > slid_x * slid_x + slid_z * slid_z + 1e-6
                {
                    pos = landed;
                    grounded = true;
                    if self.vel[1] < 0.0 {
                        self.vel[1] = 0.0;
                    }
                }
            }
        }
        self.pos = pos;
        grounded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::collision::test_floor;

    fn run(player: &mut Player, world: &CollisionWorld, input: MoveInput, steps: usize) {
        for _ in 0..steps {
            player.update(1.0 / 60.0, input, world);
        }
    }

    #[test]
    fn falls_and_lands_on_floor() {
        let w = test_floor(100.0, 0.0);
        let mut p = Player::new([0.0, 5.0, 0.0], 0.0);
        run(&mut p, &w, MoveInput::default(), 240);
        assert!(p.grounded);
        assert!((p.pos[1] - 0.0).abs() < 0.02, "y={}", p.pos[1]);
    }

    #[test]
    fn walks_forward_on_floor_without_sinking() {
        let w = test_floor(100.0, 0.0);
        let mut p = Player::new([0.0, 0.0, 0.0], 0.0);
        let input = MoveInput {
            forward: 1.0,
            ..Default::default()
        };
        run(&mut p, &w, input, 120);
        // Heading 0 faces -Z.
        assert!(p.pos[2] < -4.0, "z={}", p.pos[2]);
        assert!(p.pos[1].abs() < 0.05, "y={}", p.pos[1]);
        assert!(p.grounded);
    }

    #[test]
    fn wall_blocks_movement() {
        let mut tris = vec![
            [[-50.0, 0.0, -50.0], [50.0, 0.0, -50.0], [50.0, 0.0, 50.0]],
            [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [-50.0, 0.0, 50.0]],
        ];
        // Wall at z = -3 spanning x.
        tris.push([[-50.0, 0.0, -3.0], [50.0, 0.0, -3.0], [50.0, 5.0, -3.0]]);
        tris.push([[-50.0, 0.0, -3.0], [50.0, 5.0, -3.0], [-50.0, 5.0, -3.0]]);
        let w = CollisionWorld::new(tris);
        let mut p = Player::new([0.0, 0.0, 0.0], 0.0);
        let input = MoveInput {
            forward: 1.0,
            sprint: true,
            ..Default::default()
        };
        run(&mut p, &w, input, 240);
        assert!(p.pos[2] > -2.65, "tunneled: z={}", p.pos[2]);
        assert!(p.pos[2] < -2.4, "z={}", p.pos[2]);
    }

    #[test]
    fn steps_up_small_ledge() {
        let mut tris = vec![
            [[-50.0, 0.0, -50.0], [50.0, 0.0, -50.0], [50.0, 0.0, 50.0]],
            [[-50.0, 0.0, -50.0], [50.0, 0.0, 50.0], [-50.0, 0.0, 50.0]],
        ];
        // 0.3 m high platform beyond z = -3 (top + front face).
        tris.push([[-5.0, 0.3, -3.0], [5.0, 0.3, -3.0], [5.0, 0.3, -20.0]]);
        tris.push([[-5.0, 0.3, -3.0], [5.0, 0.3, -20.0], [-5.0, 0.3, -20.0]]);
        tris.push([[-5.0, 0.0, -3.0], [5.0, 0.0, -3.0], [5.0, 0.3, -3.0]]);
        tris.push([[-5.0, 0.0, -3.0], [5.0, 0.3, -3.0], [-5.0, 0.3, -3.0]]);
        let w = CollisionWorld::new(tris);
        let mut p = Player::new([0.0, 0.0, 0.0], 0.0);
        let input = MoveInput {
            forward: 1.0,
            ..Default::default()
        };
        run(&mut p, &w, input, 240);
        assert!(p.pos[2] < -4.0, "stuck: z={}", p.pos[2]);
        assert!((p.pos[1] - 0.3).abs() < 0.05, "y={}", p.pos[1]);
    }

    #[test]
    fn jump_leaves_ground_and_returns() {
        let w = test_floor(100.0, 0.0);
        let mut p = Player::new([0.0, 0.0, 0.0], 0.0);
        run(&mut p, &w, MoveInput::default(), 30);
        p.update(
            1.0 / 60.0,
            MoveInput {
                jump: true,
                ..Default::default()
            },
            &w,
        );
        let mut peak = 0.0f32;
        for _ in 0..120 {
            p.update(1.0 / 60.0, MoveInput::default(), &w);
            peak = peak.max(p.pos[1]);
        }
        assert!(peak > 0.5, "peak={peak}");
        assert!(p.grounded && p.pos[1].abs() < 0.02);
    }

    #[test]
    fn noclip_ignores_collision_and_toggle_resets_velocity() {
        let w = test_floor(100.0, 0.0);
        let mut p = Player::new([0.0, 0.0, 0.0], 0.0);
        p.toggle_mode();
        assert_eq!(p.mode, MoveMode::Noclip);
        p.pitch = -89.0;
        run(
            &mut p,
            &w,
            MoveInput {
                forward: 1.0,
                ..Default::default()
            },
            60,
        );
        assert!(p.pos[1] < -5.0, "y={}", p.pos[1]);
        p.toggle_mode();
        assert_eq!(p.mode, MoveMode::Walk);
        assert_eq!(p.vel, [0.0; 3]);
    }

    #[test]
    fn look_clamps_pitch_and_wraps_heading() {
        let mut p = Player::new([0.0; 3], 1.0);
        p.look(100.0, -100000.0, 0.1);
        assert_eq!(p.pitch, 89.0);
        assert!((0.0..360.0).contains(&p.heading));
    }
}
