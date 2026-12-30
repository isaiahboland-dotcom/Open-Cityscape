//! First-person weapon catalog, animation state machine, and viewmodel transform helpers.

use crate::math::{Mat4, Vec3};

/// Canonical first-person animation clip names indexed by [`WeaponRig::clip_slot`].
pub const WEAPON_CLIPS: &[&str] = &["1P_RAISE", "1P_IDLE", "1P_SHOOT", "1P_LOWER"];

/// Static definition of a retail weapon's asset paths, ballistics, and viewmodel placement.
#[derive(Debug, Clone, Copy)]
pub struct WeaponSpec {
    pub name: &'static str,
    pub mdl_path: &'static str,
    pub tex_path: &'static str,
    pub damage: f32,
    pub cooldown: f32,
    pub range: f32,
    pub viewmodel_offset: Vec3,
    pub viewmodel_scale: f32,
}

/// Retail weapon roster in default inventory order.
pub const RETAIL_WEAPONS: &[WeaponSpec] = &[
    WeaponSpec {
        name: "Pistol",
        mdl_path: "CarniModels/Weapons/pistol/pistol.mdl",
        tex_path: "CarniModels/Weapons/pistol/Pistol.tex",
        damage: 25.0,
        cooldown: 0.30,
        range: 120.0,
        viewmodel_offset: [0.18, -0.20, -0.25],
        viewmodel_scale: 1.0,
    },
    WeaponSpec {
        name: "Shotgun",
        mdl_path: "CarniModels/Weapons/shotgun/shotgun.mdl",
        tex_path: "CarniModels/Weapons/shotgun/Shotgun.tex",
        damage: 65.0,
        cooldown: 0.75,
        range: 45.0,
        viewmodel_offset: [0.20, -0.22, -0.60],
        viewmodel_scale: 0.9,
    },
    WeaponSpec {
        name: "Assault Rifle",
        mdl_path: "CarniModels/Weapons/assult_rifle/assult_rifle.mdl",
        tex_path: "CarniModels/Weapons/assult_rifle/assault_rifle.tex",
        damage: 20.0,
        cooldown: 0.15,
        range: 150.0,
        viewmodel_offset: [0.16, -0.22, -0.60],
        viewmodel_scale: 0.9,
    },
    WeaponSpec {
        name: "Sniper Rifle",
        mdl_path: "CarniModels/Weapons/Sniper/sniper.mdl",
        tex_path: "CarniModels/Weapons/Sniper/sniper256.tex",
        damage: 100.0,
        cooldown: 1.00,
        range: 300.0,
        viewmodel_offset: [0.20, -0.22, -0.60],
        viewmodel_scale: 0.9,
    },
];

/// Runtime handles for a weapon whose mesh, texture, and animation clips have been loaded.
#[derive(Debug, Clone)]
pub struct LoadedWeapon {
    pub spec_index: usize,
    pub mesh: usize,
    pub texture: Option<String>,
    /// Resolved clip indices in `[RAISE, IDLE, SHOOT, LOWER]` order.
    pub clip_indices: [usize; 4],
    /// Clip durations (seconds) in `[RAISE, IDLE, SHOOT, LOWER]` order.
    pub clip_durations: [f32; 4],
}

/// First-person weapon animation state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponAnimState {
    Raising,
    Idle,
    Shooting,
    Lowering,
}

/// Stateful controller for active weapon selection, cooldown, and viewmodel animation timing.
#[derive(Debug, Clone)]
pub struct WeaponRig {
    pub active: usize,
    pub count: usize,
    pub state: WeaponAnimState,
    pub anim_time: f32,
    pub cooldown: f32,
}

impl WeaponRig {
    /// Creates a rig starting at slot `0` in the `Raising` state with a brief equip cooldown.
    pub fn new(count: usize) -> Self {
        Self {
            active: 0,
            count,
            state: WeaponAnimState::Raising,
            anim_time: 0.0,
            cooldown: 0.25,
        }
    }

    /// Switches directly to `slot` if it is in range and different from the active slot.
    pub fn switch_to(&mut self, slot: usize) -> bool {
        if slot < self.count && slot != self.active {
            self.active = slot;
            self.state = WeaponAnimState::Raising;
            self.anim_time = 0.0;
            self.cooldown = 0.25;
            true
        } else {
            false
        }
    }

    /// Cycles the active slot by `delta` with Euclidean wrap-around.
    pub fn cycle(&mut self, delta: i32) -> bool {
        if self.count == 0 {
            return false;
        }
        let target =
            (self.active as isize + delta as isize).rem_euclid(self.count as isize) as usize;
        self.switch_to(target)
    }

    /// Attempts to fire the active weapon, entering `Shooting` and starting its cooldown.
    pub fn try_fire(&mut self, spec: &WeaponSpec) -> bool {
        if self.count == 0
            || self.cooldown > 0.0
            || matches!(
                self.state,
                WeaponAnimState::Raising | WeaponAnimState::Lowering
            )
        {
            return false;
        }
        self.state = WeaponAnimState::Shooting;
        self.anim_time = 0.0;
        self.cooldown = spec.cooldown;
        true
    }

    /// Advances cooldown and animation timers, returning one-shot clips to `Idle` when finished.
    pub fn update(&mut self, dt: f32, current_clip_duration: f32) {
        let dt = dt.max(0.0);
        self.cooldown = (self.cooldown - dt).max(0.0);
        self.anim_time += dt;
        if matches!(
            self.state,
            WeaponAnimState::Raising | WeaponAnimState::Shooting
        ) && self.anim_time >= current_clip_duration.max(0.05)
        {
            self.state = WeaponAnimState::Idle;
            self.anim_time = 0.0;
        }
    }

    /// Returns the clip slot index matching [`WEAPON_CLIPS`].
    pub fn clip_slot(&self) -> usize {
        match self.state {
            WeaponAnimState::Raising => 0,
            WeaponAnimState::Idle => 1,
            WeaponAnimState::Shooting => 2,
            WeaponAnimState::Lowering => 3,
        }
    }

    /// Returns whether the current animation state loops continuously.
    pub fn is_looping(&self) -> bool {
        self.state == WeaponAnimState::Idle
    }
}

/// Builds a column-major camera-space transform with uniform `scale` and recoil kick offset.
pub fn viewmodel_matrix(offset: Vec3, scale: f32, recoil: f32) -> Mat4 {
    [
        scale,
        0.0,
        0.0,
        0.0,
        0.0,
        scale,
        0.0,
        0.0,
        0.0,
        0.0,
        scale,
        0.0,
        offset[0],
        offset[1] - recoil * 0.02,
        offset[2] + recoil * 0.06,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raising_transitions_to_idle_after_clip_duration() {
        let mut rig = WeaponRig::new(RETAIL_WEAPONS.len());
        assert_eq!(rig.active, 0);
        assert_eq!(rig.state, WeaponAnimState::Raising);
        assert_eq!(rig.clip_slot(), 0);
        assert!(!rig.is_looping());

        rig.update(0.15, 0.30);
        assert_eq!(rig.state, WeaponAnimState::Raising);
        assert!((rig.anim_time - 0.15).abs() < 1e-6);

        rig.update(0.15, 0.30);
        assert_eq!(rig.state, WeaponAnimState::Idle);
        assert_eq!(rig.clip_slot(), 1);
        assert!(rig.is_looping());
        assert_eq!(rig.anim_time, 0.0);
    }

    #[test]
    fn firing_blocked_during_raising_then_succeeds_in_idle() {
        let spec = &RETAIL_WEAPONS[0];
        let mut rig = WeaponRig::new(RETAIL_WEAPONS.len());

        assert!(!rig.try_fire(spec));
        assert_eq!(rig.state, WeaponAnimState::Raising);

        rig.update(0.30, 0.30);
        assert_eq!(rig.state, WeaponAnimState::Idle);
        assert_eq!(rig.cooldown, 0.0);

        assert!(rig.try_fire(spec));
        assert_eq!(rig.state, WeaponAnimState::Shooting);
        assert_eq!(rig.clip_slot(), 2);
        assert!(!rig.is_looping());
        assert_eq!(rig.anim_time, 0.0);
        assert!((rig.cooldown - spec.cooldown).abs() < 1e-6);
    }

    #[test]
    fn rapid_refire_blocked_until_cooldown_expires_and_shooting_returns_to_idle() {
        let spec = &RETAIL_WEAPONS[2]; // Assault Rifle, cd 0.15
        let mut rig = WeaponRig::new(RETAIL_WEAPONS.len());
        rig.update(0.25, 0.25);

        assert!(rig.try_fire(spec));
        assert!(!rig.try_fire(spec));

        rig.update(0.10, 0.20);
        assert_eq!(rig.state, WeaponAnimState::Shooting);
        assert!((rig.cooldown - 0.05).abs() < 1e-6);
        assert!(!rig.try_fire(spec));

        rig.update(0.05, 0.20);
        assert!(rig.cooldown < 1e-6, "cooldown={}", rig.cooldown);
        assert_eq!(rig.state, WeaponAnimState::Shooting);

        // Once the clip finishes, the rig returns to Idle.
        rig.update(0.05, 0.20);
        assert_eq!(rig.state, WeaponAnimState::Idle);
        assert_eq!(rig.anim_time, 0.0);

        assert!(rig.try_fire(spec));
    }

    #[test]
    fn switch_to_and_cycle_wrap_cleanly_and_trigger_raising() {
        let mut rig = WeaponRig::new(4);
        rig.update(0.30, 0.30);
        assert_eq!(rig.state, WeaponAnimState::Idle);

        // Switching to the already-active slot is a no-op.
        assert!(!rig.switch_to(0));
        // Out-of-range slot is rejected.
        assert!(!rig.switch_to(4));

        assert!(rig.switch_to(2));
        assert_eq!(rig.active, 2);
        assert_eq!(rig.state, WeaponAnimState::Raising);
        assert_eq!(rig.anim_time, 0.0);
        assert!((rig.cooldown - 0.25).abs() < 1e-6);

        rig.update(0.30, 0.30);
        assert!(rig.cycle(2));
        assert_eq!(rig.active, 0);
        assert_eq!(rig.state, WeaponAnimState::Raising);

        rig.update(0.30, 0.30);
        assert!(rig.cycle(-1));
        assert_eq!(rig.active, 3);
        assert_eq!(rig.state, WeaponAnimState::Raising);

        let mut empty = WeaponRig::new(0);
        assert!(!empty.cycle(1));
        assert!(!empty.switch_to(0));
    }

    #[test]
    fn viewmodel_matrix_applies_scale_offset_and_recoil() {
        let offset = [0.18, -0.20, -0.25];
        let scale = 0.9;
        let recoil = 0.5;
        let m = viewmodel_matrix(offset, scale, recoil);

        assert!((m[0] - scale).abs() < 1e-6);
        assert!((m[5] - scale).abs() < 1e-6);
        assert!((m[10] - scale).abs() < 1e-6);
        assert!((m[15] - 1.0).abs() < 1e-6);

        assert!((m[12] - 0.18).abs() < 1e-6);
        assert!((m[13] - (-0.20 - 0.5 * 0.02)).abs() < 1e-6);
        assert!((m[14] - (-0.25 + 0.5 * 0.06)).abs() < 1e-6);

        for i in [1, 2, 3, 4, 6, 7, 8, 9, 11] {
            assert_eq!(m[i], 0.0);
        }
    }
}
