//! `eframe` application: window, input, first-person camera, GL paint callback, and HUD.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Color32, Key, RichText};
use eframe::egui_glow;

use crate::combat::{cast_ray_actors, Ray, PLAYER_MAX_HEALTH};
use crate::gpu::{DynamicDraw, GpuRenderer, ViewmodelDraw};
use crate::math::{look_to, mat4_mul, perspective, Mat4};
use crate::player::{MoveInput, MoveMode, Player};
use crate::sim::spawn_player;
use crate::spawn::SpawnSource;
use crate::weapon::{viewmodel_matrix, WeaponAnimState, WeaponRig, RETAIL_WEAPONS};
use crate::world::LoadedWorld;

const FOV_DEG: f32 = 75.0;
const NEAR: f32 = 0.1;
const FAR: f32 = 4000.0;
const MOUSE_SENSITIVITY_DEG: f32 = 0.12;

struct FrameInput {
    move_input: MoveInput,
    look: (f32, f32),
    toggle_mode: bool,
    switch_weapon: Option<usize>,
    scroll_delta: i32,
    fire: bool,
    respawn: bool,
}

pub struct EngineApp {
    world: LoadedWorld,
    player: Player,
    renderer: Arc<Mutex<GpuRenderer>>,
    weapon_rig: WeaponRig,
    player_health: f32,
    hit_flash_timer: f32,
    damage_flash_timer: f32,
    grabbed: bool,
    started: Instant,
    last_frame: Instant,
    fps: f32,
}

impl EngineApp {
    pub fn new(world: LoadedWorld, renderer: GpuRenderer) -> Self {
        let player = spawn_player(&world.spawn);
        let weapon_rig = WeaponRig::new(world.weapons.len());
        let now = Instant::now();
        Self {
            world,
            player,
            renderer: Arc::new(Mutex::new(renderer)),
            weapon_rig,
            player_health: PLAYER_MAX_HEALTH,
            hit_flash_timer: 0.0,
            damage_flash_timer: 0.0,
            grabbed: false,
            started: now,
            last_frame: now,
            fps: 0.0,
        }
    }

    fn set_grab(&mut self, ctx: &egui::Context, grab: bool) {
        if self.grabbed == grab {
            return;
        }
        self.grabbed = grab;
        // Windows and X11 only support confinement; macOS only supports locking.
        let mode = if !grab {
            egui::CursorGrab::None
        } else if cfg!(target_os = "macos") {
            egui::CursorGrab::Locked
        } else {
            egui::CursorGrab::Confined
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(mode));
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(!grab));
    }

    fn read_input(&mut self, ctx: &egui::Context) -> FrameInput {
        let grabbed = self.grabbed;
        ctx.input(|i| {
            let axis = |pos: &[Key], neg: &[Key]| {
                let p = pos.iter().any(|k| i.key_down(*k)) as i32;
                let n = neg.iter().any(|k| i.key_down(*k)) as i32;
                (p - n) as f32
            };
            let move_input = MoveInput {
                forward: axis(&[Key::W, Key::ArrowUp], &[Key::S, Key::ArrowDown]),
                strafe: axis(&[Key::D, Key::ArrowRight], &[Key::A, Key::ArrowLeft]),
                sprint: i.modifiers.shift,
                jump: i.key_down(Key::Space),
                descend: i.modifiers.ctrl,
            };
            let mut look = (0.0f32, 0.0f32);
            if grabbed {
                for ev in &i.raw.events {
                    if let egui::Event::MouseMoved(d) = ev {
                        look.0 += d.x;
                        look.1 += d.y;
                    }
                }
            } else if i.pointer.primary_down() {
                let d = i.pointer.delta();
                look = (d.x, d.y);
            }
            let toggle_mode = i.key_pressed(Key::V) || i.key_pressed(Key::F1);
            let switch_weapon = if i.key_pressed(Key::Num1) {
                Some(0)
            } else if i.key_pressed(Key::Num2) {
                Some(1)
            } else if i.key_pressed(Key::Num3) {
                Some(2)
            } else if i.key_pressed(Key::Num4) {
                Some(3)
            } else {
                None
            };
            let scroll_y = i.raw_scroll_delta.y;
            let scroll_delta = if scroll_y > 1.0 {
                -1
            } else if scroll_y < -1.0 {
                1
            } else {
                0
            };
            let fire = grabbed && i.pointer.button_pressed(egui::PointerButton::Primary);
            let respawn = i.key_pressed(Key::R);
            FrameInput {
                move_input,
                look,
                toggle_mode,
                switch_weapon,
                scroll_delta,
                fire,
                respawn,
            }
        })
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = look_to(self.player.eye(), self.player.forward(), [0.0, 1.0, 0.0]);
        let proj = perspective(FOV_DEG.to_radians(), aspect, NEAR, FAR);
        mat4_mul(&proj, &view)
    }

    fn draw_hud(&self, ctx: &egui::Context) {
        let stats = self.renderer.lock().map(|r| r.stats).unwrap_or_default();
        let w = &self.world;
        let spawn = match &w.spawn.source {
            SpawnSource::PlayerMarker(id) => format!("PlayerMarker #{id}"),
            SpawnSource::SectorCenter => "sector center".to_string(),
            SpawnSource::Origin => "origin".to_string(),
        };
        let mode_color = match self.player.mode {
            MoveMode::Walk => Color32::from_rgb(120, 230, 120),
            MoveMode::Noclip => Color32::from_rgb(255, 200, 90),
        };
        let alive = self.world.actors.iter().filter(|a| a.is_alive()).count();
        let killed = self.world.actors.len().saturating_sub(alive);
        egui::Area::new(egui::Id::new("hud"))
            .fixed_pos(egui::pos2(8.0, 8.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_black_alpha(150))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        let mono = |s: String| RichText::new(s).monospace().color(Color32::WHITE);
                        ui.label(mono(format!("FPS {:.0}", self.fps)));
                        ui.label(mono(format!("Map  {}", w.map_name)));
                        let p = self.player.pos;
                        ui.label(mono(format!(
                            "Pos  {:.1} {:.1} {:.1}  hdg {:.0}",
                            p[0], p[1], p[2], self.player.heading
                        )));
                        ui.label(mono(format!(
                            "Brushes {}  Entities {}  Textures {}/{}",
                            w.scene.brush_count,
                            w.scene.entity_count,
                            w.textures.len(),
                            w.texture_requested
                        )));
                        ui.label(mono(format!(
                            "Models {}/{} drawn  Tris {}  Spawn {}",
                            stats.models_drawn, stats.models_total, w.scene.render_triangles, spawn
                        )));
                        ui.label(mono(format!("Dinos  {alive} alive / {killed} killed")));
                        ui.label(
                            RichText::new(format!(
                                "Mode {}{}",
                                self.player.mode.label(),
                                if self.player.mode == MoveMode::Walk && !self.player.grounded {
                                    "  [airborne]"
                                } else {
                                    ""
                                }
                            ))
                            .monospace()
                            .color(mode_color),
                        );
                        if !self.grabbed {
                            ui.label(
                                RichText::new("Click: capture mouse   Esc: release   V/F1: Walk/Noclip   Shift: sprint   Space: jump   LMB: fire   1-4/Scroll: weapon   R: respawn")
                                    .monospace()
                                    .color(Color32::LIGHT_GRAY),
                            );
                        }
                    });
            });

        let hp_color = if self.player_health > 60.0 {
            Color32::from_rgb(120, 230, 120)
        } else if self.player_health > 30.0 {
            Color32::from_rgb(245, 220, 90)
        } else {
            Color32::from_rgb(245, 90, 90)
        };
        let weapon_label = self
            .world
            .weapons
            .get(self.weapon_rig.active)
            .map(|lw| {
                format!(
                    "[{}] {}",
                    self.weapon_rig.active + 1,
                    RETAIL_WEAPONS[lw.spec_index].name
                )
            })
            .unwrap_or_else(|| "No weapons".to_string());

        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("combat_hud"))
            .fixed_pos(egui::pos2(8.0, (screen.height() - 62.0).max(8.0)))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_black_alpha(150))
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("HP  {:.0}", self.player_health.ceil()))
                                .monospace()
                                .strong()
                                .color(hp_color),
                        );
                        ui.label(
                            RichText::new(format!("Weapon  {weapon_label}"))
                                .monospace()
                                .color(Color32::WHITE),
                        );
                    });
            });

        if self.player_health <= 0.0 {
            egui::Area::new(egui::Id::new("death_banner"))
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .interactable(false)
                .show(ctx, |ui| {
                    egui::Frame::none()
                        .fill(Color32::from_rgba_unmultiplied(80, 0, 0, 200))
                        .inner_margin(16.0)
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("YOU DIED — Press R to Respawn")
                                    .monospace()
                                    .strong()
                                    .size(22.0)
                                    .color(Color32::WHITE),
                            );
                        });
                });
        }
    }
}

impl eframe::App for EngineApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.world.clear_color;
        [c[0], c[1], c[2], 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        let raw_dt = (now - self.last_frame).as_secs_f32();
        self.last_frame = now;
        if raw_dt > 0.0 {
            let inst = 1.0 / raw_dt;
            self.fps = if self.fps == 0.0 {
                inst
            } else {
                self.fps * 0.95 + inst * 0.05
            };
        }
        let dt = raw_dt.min(0.1);
        self.hit_flash_timer = (self.hit_flash_timer - dt).max(0.0);
        self.damage_flash_timer = (self.damage_flash_timer - dt).max(0.0);

        if ctx.input(|i| i.key_pressed(Key::Escape))
            || ctx.input(|i| i.viewport().focused == Some(false))
        {
            self.set_grab(ctx, false);
        }
        let inp = self.read_input(ctx);

        if self.player_health <= 0.0 {
            if inp.respawn {
                self.player_health = PLAYER_MAX_HEALTH;
                self.player = spawn_player(&self.world.spawn);
                self.hit_flash_timer = 0.0;
                self.damage_flash_timer = 0.0;
            }
        } else {
            if inp.toggle_mode {
                self.player.toggle_mode();
            }
            self.player
                .look(inp.look.0, inp.look.1, MOUSE_SENSITIVITY_DEG);
            self.player
                .update(dt, inp.move_input, &self.world.scene.collision);

            if let Some(slot) = inp.switch_weapon {
                self.weapon_rig.switch_to(slot);
            } else if inp.scroll_delta != 0 {
                self.weapon_rig.cycle(inp.scroll_delta);
            }
            let clip_duration = self
                .world
                .weapons
                .get(self.weapon_rig.active)
                .map(|lw| lw.clip_durations[self.weapon_rig.clip_slot()])
                .unwrap_or(0.3);
            self.weapon_rig.update(dt, clip_duration);

            if inp.fire {
                if let Some(lw) = self.world.weapons.get(self.weapon_rig.active) {
                    let spec = &RETAIL_WEAPONS[lw.spec_index];
                    if self.weapon_rig.try_fire(spec) {
                        let targets: Vec<(usize, _)> = self
                            .world
                            .actors
                            .iter()
                            .enumerate()
                            .filter(|(_, a)| a.is_alive())
                            .map(|(idx, a)| (idx, a.world_aabb()))
                            .collect();
                        let ray = Ray {
                            origin: self.player.eye(),
                            dir: self.player.forward(),
                        };
                        if let Some((hit_idx, _dist)) = cast_ray_actors(ray, spec.range, &targets) {
                            self.world.actors[hit_idx].apply_damage(spec.damage);
                            self.hit_flash_timer = 0.18;
                        }
                    }
                }
            }
        }

        let player_alive = self.player_health > 0.0;
        let player_noclip = self.player.mode == MoveMode::Noclip;
        let mut melee_damage = 0.0f32;
        for actor in &mut self.world.actors {
            melee_damage += actor.update(
                dt,
                self.player.pos,
                player_alive,
                player_noclip,
                &self.world.scene.collision,
            );
        }
        if melee_damage > 0.0 && self.player_health > 0.0 {
            self.player_health = (self.player_health - melee_damage).max(0.0);
            self.damage_flash_timer = 0.25;
        }

        let mut dynamic = Vec::new();
        for actor in &self.world.actors {
            let (clip_slot, looping) = actor.clip_slot_and_looping();
            let matrix = actor.model_matrix();
            let world_center = actor.world_center();
            for part in &actor.parts {
                dynamic.push(DynamicDraw {
                    mesh: part.mesh,
                    texture: part.texture.clone(),
                    matrix,
                    world_center,
                    world_radius: actor.world_radius,
                    clip_index: part.clip_indices[clip_slot],
                    anim_time: actor.anim_time,
                    looping,
                });
            }
        }

        let time = self.started.elapsed().as_secs_f32();
        let mut clicked = false;
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
                clicked = resp.clicked();
                let aspect = rect.width() / rect.height().max(1.0);
                let vp = self.view_proj(aspect);
                let eye = self.player.eye();
                let viewmodel = self.world.weapons.get(self.weapon_rig.active).map(|lw| {
                    let spec = &RETAIL_WEAPONS[lw.spec_index];
                    let proj = perspective(65f32.to_radians(), aspect, 0.02, 20.0);
                    let recoil = if self.weapon_rig.state == WeaponAnimState::Shooting {
                        (1.0 - self.weapon_rig.anim_time / 0.18).max(0.0)
                    } else {
                        0.0
                    };
                    let model =
                        viewmodel_matrix(spec.viewmodel_offset, spec.viewmodel_scale, recoil);
                    ViewmodelDraw {
                        mesh: lw.mesh,
                        texture: lw.texture.clone(),
                        proj,
                        model,
                        clip_index: lw.clip_indices[self.weapon_rig.clip_slot()],
                        anim_time: self.weapon_rig.anim_time,
                        looping: self.weapon_rig.is_looping(),
                    }
                });
                let renderer = Arc::clone(&self.renderer);
                ui.painter().add(egui::PaintCallback {
                    rect,
                    callback: Arc::new(egui_glow::CallbackFn::new(move |_info, _painter| {
                        if let Ok(mut r) = renderer.lock() {
                            r.draw(&vp, eye, time, &dynamic, viewmodel.as_ref());
                        }
                    })),
                });

                // Subtle red damage flash overlay.
                if self.damage_flash_timer > 0.0 {
                    let alpha = ((self.damage_flash_timer / 0.25) * 90.0).clamp(0.0, 90.0) as u8;
                    ui.painter().rect_filled(
                        rect,
                        0.0,
                        Color32::from_rgba_unmultiplied(200, 0, 0, alpha),
                    );
                }

                // Crosshair (+ hit marker ticks on hit flash).
                let c = rect.center();
                let hit = self.hit_flash_timer > 0.0;
                let crosshair_color = if hit {
                    Color32::from_rgb(255, 95, 35)
                } else {
                    Color32::from_white_alpha(200)
                };
                let stroke =
                    egui::Stroke::new(if hit { 2.0_f32 } else { 1.5_f32 }, crosshair_color);
                ui.painter()
                    .line_segment([c - egui::vec2(6.0, 0.0), c + egui::vec2(6.0, 0.0)], stroke);
                ui.painter()
                    .line_segment([c - egui::vec2(0.0, 6.0), c + egui::vec2(0.0, 6.0)], stroke);
                if hit {
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                        let a = c + egui::vec2(sx * 4.5, sy * 4.5);
                        let b = c + egui::vec2(sx * 10.5, sy * 10.5);
                        ui.painter().line_segment([a, b], stroke);
                    }
                }
            });
        if clicked {
            self.set_grab(ctx, true);
        }

        self.draw_hud(ctx);
        ctx.request_repaint();
    }
}
