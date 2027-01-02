//! Player physics, game modes, mining, block placement, raycasting, health, armor, oxygen, and fire.

use crate::block_ids::{block, is_grass_like_block, is_leaves_block};
use crate::blocks::{block_def, item_def, MaterialKind, ShapeKind, ToolKind, TOOL_SPEED};
use crate::growth::BoneMealResult;
use crate::inventory::Inventory;
use crate::mobs::Mob;
use crate::perspective::look_vector;
use crate::planet_frame::{
    surface_flight_speed_factor, ATMOSPHERIC_CLIMB_SPEED, ATMOSPHERIC_FLIGHT_SPEED,
    HANDOFF_ALTITUDE, SURFACE_EYE,
};
use crate::shapes::{aabb_blocked, snow_collision_height, torch_meta, BlockAccess};
use crate::terrain_common::HEIGHT;
use crate::water::{fluid_current, is_water_replaceable};
use crate::world::World;
use serde::{Deserialize, Serialize};

pub const GRAVITY: f32 = 30.0;
pub const JUMP_V: f32 = 8.5;
pub const WALK_SPEED: f32 = 6.0;
pub const SWIM_SPEED: f32 = 3.2;
const SPRINT_FACTOR: f32 = 1.45;
pub const SPRINT_SPEED: f32 = WALK_SPEED * SPRINT_FACTOR;
pub const FAST_SWIM_SPEED: f32 = SWIM_SPEED * SPRINT_FACTOR;
pub const FLY_SPEED: f32 = 18.0;
pub const FLY_VSPEED: f32 = 15.0;
pub const REACH: f32 = 5.0;
pub const HALF_W: f32 = 0.3;
pub const P_HEIGHT: f32 = 1.8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stance {
    #[default]
    Standing,
    Crouching,
    Prone,
}

impl Stance {
    pub const fn height(self) -> f32 {
        match self {
            Self::Standing => P_HEIGHT,
            // Leave a little room above the head for the last landing substep.
            Self::Crouching => 1.42,
            Self::Prone => 0.68,
        }
    }

    pub const fn speed(self) -> f32 {
        match self {
            Self::Standing => WALK_SPEED,
            Self::Crouching => 2.4,
            Self::Prone => 1.4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    #[default]
    Survival,
    Creative,
    Spectator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwimMode {
    Surface,
    Dive,
}

impl GameMode {
    pub fn next(self) -> Self {
        match self {
            GameMode::Survival => GameMode::Creative,
            GameMode::Creative => GameMode::Spectator,
            GameMode::Spectator => GameMode::Survival,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GameMode::Survival => "生存",
            GameMode::Creative => "创造",
            GameMode::Spectator => "旁观",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MoveInput {
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
    pub auto_jump: bool,
    pub sprint: bool,
    /// One press, independent of the number of physics substeps.
    pub toggle_prone: bool,
    pub descend: bool,
    pub boost: bool,
}

/// Common pilot controls at both sides of the orbital handoff. Diagonals and
/// simultaneous forward/climb inputs share one normalized thrust vector.
pub fn atmospheric_velocity(yaw: f64, pitch: f64, input: MoveInput) -> crate::eclipse::Vec3d {
    let look = look_vector(yaw, pitch);
    let f = input.forward as f64;
    let strafe = input.strafe as f64;
    let x = f * look.x + strafe * yaw.cos();
    let y = f * look.y + (input.jump as i32 - input.descend as i32) as f64;
    let z = f * look.z - strafe * yaw.sin();
    let gain = surface_flight_speed_factor(HANDOFF_ALTITUDE, input.boost)
        / (x * x + y * y + z * z).sqrt().max(1.);
    crate::eclipse::Vec3d::new(
        x * ATMOSPHERIC_FLIGHT_SPEED * gain,
        y * ATMOSPHERIC_CLIMB_SPEED * gain,
        z * ATMOSPHERIC_FLIGHT_SPEED * gain,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RayHit {
    pub bx: i32,
    pub by: i32,
    pub bz: i32,
    pub nx: i32,
    pub ny: i32,
    pub nz: i32,
    pub block_id: u8,
}

#[derive(Debug, Clone)]
pub struct PlayerState {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub spawn: [f32; 3],
    pub on_ground: bool,
    pub sprinting: bool,
    pub stance: Stance,
    prone_requested: bool,
    height: f32,
    pub flying: bool,
    pub auto_land: bool,
    pub mode: GameMode,
    pub hp: i32,
    pub max_hp: i32,
    pub air: f32,
    pub air_max: f32,
    pub invuln: f32,
    pub hurt_flash: f32,
    pub fire_timer: f32,
    pub fire_tick: f32,
    pub lava_tick: f32,
    pub drown_tick: f32,
    pub regen_timer: f32,
    pub eye_in_water: bool,
    pub eye_in_lava: bool,
    pub feet_in_water: bool,
    pub feet_in_lava: bool,
    pub selected_slot: usize,
    pub inventory: Inventory,
    pub wardrobe: crate::appearance::Wardrobe,
    pub mining_target: Option<(i32, i32, i32)>,
    pub mining_progress: f32,
    pub swing_timer: f32,
    pub mounted_boat: Option<usize>,
}

impl PlayerState {
    pub fn new(spawn: [f32; 3]) -> Self {
        Self {
            x: spawn[0],
            y: spawn[1],
            z: spawn[2],
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            spawn,
            on_ground: false,
            sprinting: false,
            stance: Stance::Standing,
            prone_requested: false,
            height: P_HEIGHT,
            flying: false,
            auto_land: false,
            mode: GameMode::Survival,
            hp: 20,
            max_hp: 20,
            air: 15.0,
            air_max: 15.0,
            invuln: 0.0,
            hurt_flash: 0.0,
            fire_timer: 0.0,
            fire_tick: 0.0,
            lava_tick: 0.0,
            drown_tick: 0.0,
            regen_timer: 0.0,
            eye_in_water: false,
            eye_in_lava: false,
            feet_in_water: false,
            feet_in_lava: false,
            selected_slot: 0,
            inventory: Inventory::new(),
            wardrobe: Default::default(),
            mining_target: None,
            mining_progress: 0.0,
            swing_timer: 0.0,
            mounted_boat: None,
        }
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Blend through the crouch on the way down to, or up from, the ground.
    pub fn crouch_amount(&self) -> f32 {
        ((P_HEIGHT - self.height) / (P_HEIGHT - Stance::Crouching.height())).clamp(0., 1.)
    }

    pub fn prone_amount(&self) -> f32 {
        let crouch = Stance::Crouching.height();
        ((crouch - self.height) / (crouch - Stance::Prone.height())).clamp(0., 1.)
    }

    #[inline]
    pub fn eye_y(&self) -> f64 {
        self.y as f64 + SURFACE_EYE - (P_HEIGHT - self.height) as f64
    }

    #[inline]
    pub fn eye_pos(&self) -> [f32; 3] {
        [self.x, self.eye_y() as f32, self.z]
    }

    pub fn swim_mode(&self) -> Option<SwimMode> {
        if self.flying || self.mounted_boat.is_some() || self.mode == GameMode::Spectator {
            None
        } else if self.eye_in_water && self.stance != Stance::Prone {
            Some(SwimMode::Dive)
        } else if self.feet_in_water && !self.on_ground {
            Some(SwimMode::Surface)
        } else {
            None
        }
    }

    pub fn wants_prone(&self) -> bool {
        self.prone_requested
    }

    /// For spawn, loading and boarding. Normal changes go through headroom checks.
    pub fn restore_stance(&mut self, stance: Stance) {
        self.stance = stance;
        self.prone_requested = stance == Stance::Prone;
        self.height = stance.height();
        self.sprinting = false;
    }

    fn blocked_at(world: &World, x: f32, y: f32, z: f32, height: f32) -> bool {
        aabb_blocked(
            world,
            x - HALF_W,
            y,
            z - HALF_W,
            x + HALF_W,
            y + height,
            z + HALF_W,
        )
    }

    pub(crate) fn fitting_stance(&self, world: &World, crouch: bool) -> Stance {
        // Check the whole footprint again while rising, including after a sideways step.
        let fits = |stance: Stance| {
            stance.height() <= self.height
                || !Self::blocked_at(world, self.x, self.y, self.z, stance.height())
        };
        if self.prone_requested {
            Stance::Prone
        } else if !crouch && fits(Stance::Standing) {
            Stance::Standing
        } else if fits(Stance::Crouching) {
            Stance::Crouching
        } else {
            Stance::Prone
        }
    }

    fn update_stance(&mut self, world: &World, crouch: bool, dt: f32) {
        self.stance = self.fitting_stance(world, crouch);
        // The view, interaction rays, collision box and body share a single transition.
        let delta = 4.8 * dt;
        self.height = self
            .stance
            .height()
            .clamp(self.height - delta, self.height + delta);
    }

    #[inline]
    pub fn in_shuttle(&self) -> bool {
        self.mode == GameMode::Survival && self.flying
    }

    pub fn cancel_mining(&mut self) {
        self.mining_target = None;
        self.mining_progress = 0.;
    }

    pub fn set_mode(&mut self, mode: GameMode) {
        if self.mode == mode {
            return;
        }
        self.cancel_mining();
        self.mode = mode;
        self.auto_land = false;
        if mode == GameMode::Spectator {
            self.restore_stance(Stance::Standing);
            self.flying = true;
            self.on_ground = false;
        } else if mode == GameMode::Survival && self.flying {
            // Free flight is not a survival shuttle. Resume gravity from rest.
            self.flying = false;
            self.on_ground = false;
            [self.vx, self.vy, self.vz] = [0.; 3];
            self.roll = 0.;
        }
    }

    pub fn toggle_flight_or_shuttle(&mut self) {
        match self.mode {
            GameMode::Spectator => self.flying = true,
            GameMode::Creative => {
                self.flying = !self.flying;
                self.auto_land = false;
                if self.flying {
                    self.vy = 0.0;
                }
            }
            GameMode::Survival => {
                if !self.flying {
                    self.flying = true;
                    self.auto_land = false;
                    self.vy = 4.0;
                } else {
                    self.auto_land = !self.auto_land;
                }
            }
        }
    }

    pub fn damage(&mut self, amount: i32, bypass_armor: bool) -> bool {
        if self.mode != GameMode::Survival || self.invuln > 0.0 || self.hp <= 0 || amount <= 0 {
            return false;
        }
        let dmg = if bypass_armor {
            amount
        } else {
            let pts = self.inventory.total_defense() as f32;
            let red = (pts * 0.04).min(0.8);
            self.inventory.damage_armor();
            ((amount as f32 * (1.0 - red)).round() as i32).max(1)
        };
        self.hp = (self.hp - dmg).max(0);
        self.invuln = 0.6;
        self.hurt_flash = 1.0;
        self.regen_timer = 0.0;
        true
    }

    pub fn heal(&mut self, amount: i32) -> bool {
        if self.hp >= self.max_hp || self.hp <= 0 {
            return false;
        }
        self.hp = (self.hp + amount).min(self.max_hp);
        self.regen_timer = 0.0;
        true
    }

    pub fn respawn(&mut self) {
        self.cancel_mining();
        self.restore_stance(Stance::Standing);
        self.x = self.spawn[0];
        self.y = self.spawn[1];
        self.z = self.spawn[2];
        self.vx = 0.0;
        self.vy = 0.0;
        self.vz = 0.0;
        self.hp = self.max_hp;
        self.air = self.air_max;
        self.fire_timer = 0.0;
        self.invuln = 1.0;
        self.flying = self.mode == GameMode::Spectator;
        self.auto_land = false;
    }

    fn level_flight_view(&mut self, dt: f32) {
        if self.roll == 0.0 {
            return;
        }
        let keep = crate::planet_frame::smooth_band(
            self.y as f64,
            crate::planet_frame::ROLL_LEVEL_ALTITUDE - 40.0,
            HANDOFF_ALTITUDE,
        ) as f32;
        let decay = (-dt * 5.7 * (1.0 - keep)).exp();
        let limit = dt * std::f32::consts::FRAC_PI_3;
        let removed = (self.roll * (1.0 - decay)).clamp(-limit, limit);
        // Looking straight down, screen orientation depends on yaw + roll
        // (yaw - roll looking up). Transfer the lost roll into yaw for steep
        // dives, leaving normal forward flight on its original heading.
        let steep = crate::planet_frame::smooth_band(
            self.pitch.abs() as f64,
            60_f64.to_radians(),
            80_f64.to_radians(),
        ) as f32;
        self.yaw -= removed * self.pitch.sin() * steep;
        self.roll -= removed;
        if self.roll.abs() < 1e-6 {
            self.roll = 0.0;
        }
    }

    /// Substepped physics (`<= 1/120s`) returning `true` when player crosses `HANDOFF_ALTITUDE` into space.
    pub fn step_physics(&mut self, world: &World, input: MoveInput, dt: f32) -> bool {
        self.step_physics_with_mobs(world, input, dt, &mut [])
    }

    /// Resolve animal contact in the same small steps as terrain, even while sprinting.
    pub fn step_physics_with_mobs(
        &mut self,
        world: &World,
        input: MoveInput,
        dt: f32,
        mobs: &mut [Mob],
    ) -> bool {
        let dt = dt.clamp(0.0, 0.1);
        self.invuln = (self.invuln - dt).max(0.0);
        self.hurt_flash = (self.hurt_flash - dt * 3.0).max(0.0);
        self.swing_timer = (self.swing_timer - dt * 4.5).max(0.0);

        if self.mounted_boat.is_some() {
            self.restore_stance(Stance::Standing);
            return false;
        }
        // An old save or a respawn can start with snow already around the feet.
        if self.mode != GameMode::Spectator {
            if let Some(y) = self.snow_step(world, self.x, self.z, 1.) {
                self.y = y;
            }
        }
        if self.flying || self.mode == GameMode::Spectator {
            self.prone_requested = false;
        } else if input.toggle_prone
            && (self.on_ground
                || self.prone_requested
                || (self.vy <= 0. && Self::blocked_at(world, self.x, self.y - 0.04, self.z, 0.04)))
        {
            self.prone_requested = !self.prone_requested;
        }
        let sprint = input.sprint
            && input.forward > 0.
            && !self.prone_requested
            && !self.flying
            && self.mode != GameMode::Spectator;

        let steps = ((dt * 120.0).ceil() as usize).clamp(1, 12);
        let h = dt / steps as f32;
        let has_planet_space = world.terrain.surface_size.is_some();

        for _ in 0..steps {
            self.update_stance(
                world,
                input.descend
                    && !self.flying
                    && !(self.eye_in_water || self.feet_in_water && !self.on_ground),
                h,
            );
            let feet_b = world.get_block(
                self.x.floor() as i32,
                (self.y + 0.1).floor() as i32,
                self.z.floor() as i32,
            );
            let eye_b = world.get_block(
                self.x.floor() as i32,
                (self.eye_y() as f32).floor() as i32,
                self.z.floor() as i32,
            );
            self.feet_in_water = crate::block_ids::is_water(feet_b);
            self.feet_in_lava = feet_b == block::LAVA;
            self.eye_in_water = crate::block_ids::is_water(eye_b) && {
                let [x, y, z] = self.eye_pos().map(|v| v.floor() as i32);
                let covered = crate::block_ids::is_water(world.get_block(x, y + 1, z));
                self.eye_y() as f32 - (y as f32)
                    < crate::water::fluid_top_height(block::WATER, world.get_meta(x, y, z), covered)
            };
            self.eye_in_lava = eye_b == block::LAVA;
            self.sprinting = sprint
                && self.height == P_HEIGHT
                && !self.feet_in_lava
                && if self.feet_in_water {
                    self.swim_mode().is_some()
                } else {
                    !input.descend
                };

            let (sy, cy) = self.yaw.sin_cos();
            let fwd_x = -sy;
            let fwd_z = -cy;
            let right_x = cy;
            let right_z = -sy;

            let mut mx = fwd_x * input.forward + right_x * input.strafe;
            let mut mz = fwd_z * input.forward + right_z * input.strafe;
            let ml = (mx * mx + mz * mz).sqrt();
            if ml > 1e-4 {
                mx /= ml;
                mz /= ml;
            }

            if self.flying || self.mode == GameMode::Spectator {
                let atmo_t = if self.y > 140.0 {
                    ((self.y - 140.0) / 140.0).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let boost = surface_flight_speed_factor(self.y as f64, input.boost) as f32;
                let sp =
                    (FLY_SPEED + (ATMOSPHERIC_FLIGHT_SPEED as f32 - FLY_SPEED) * atmo_t) * boost;
                let vs =
                    (FLY_VSPEED + (ATMOSPHERIC_CLIMB_SPEED as f32 - FLY_VSPEED) * atmo_t) * boost;

                let mut target_vx = mx * sp;
                let mut target_vz = mz * sp;
                let mut target_vy = 0.0_f32;
                if self.auto_land && self.mode == GameMode::Survival {
                    target_vy = -12.0;
                } else {
                    if input.jump {
                        target_vy += vs;
                    }
                    if input.descend {
                        target_vy -= vs;
                    }
                }
                if (self.mode == GameMode::Spectator || self.y > 165.0)
                    && input.forward.abs() > 0.01
                {
                    let look = look_vector(self.yaw as f64, self.pitch as f64);
                    let high_t = if self.mode == GameMode::Spectator {
                        1.0
                    } else {
                        ((self.y - 165.0) / 70.0).clamp(0.0, 1.0)
                    };
                    let horiz_vx = (look.x as f32 * input.forward + right_x * input.strafe) * sp;
                    let horiz_vz = (look.z as f32 * input.forward + right_z * input.strafe) * sp;
                    target_vx = target_vx + (horiz_vx - target_vx) * high_t;
                    target_vz = target_vz + (horiz_vz - target_vz) * high_t;
                    target_vy += look.y as f32 * input.forward * sp * high_t;
                }

                let upper =
                    crate::planet_frame::smooth_band(self.y as f64, 235., HANDOFF_ALTITUDE) as f32;
                if upper > 0. {
                    let pilot = atmospheric_velocity(self.yaw as f64, self.pitch as f64, input);
                    let gain =
                        boost as f64 / surface_flight_speed_factor(HANDOFF_ALTITUDE, input.boost);
                    let target = pilot.scale(gain);
                    target_vx += upper * (target.x as f32 - target_vx);
                    target_vz += upper * (target.z as f32 - target_vz);
                    if !self.auto_land || input.descend || input.jump || input.forward.abs() > 0.01
                    {
                        target_vy += upper * (target.y as f32 - target_vy);
                    }
                }

                self.level_flight_view(h);

                let a = 1.0 - (-10.0 * h).exp();
                self.vx += (target_vx - self.vx) * a;
                self.vy += (target_vy - self.vy) * a;
                self.vz += (target_vz - self.vz) * a;

                if self.mode == GameMode::Spectator {
                    self.x += self.vx * h;
                    self.y += self.vy * h;
                    self.z += self.vz * h;
                } else {
                    self.move_and_collide(world, h, false, mobs);
                    if self.in_shuttle() && (self.on_ground || self.feet_in_water) {
                        self.flying = false;
                        self.auto_land = false;
                    }
                }
            } else {
                let speed = if self.feet_in_lava {
                    1.9
                } else if self.feet_in_water && self.sprinting {
                    FAST_SWIM_SPEED
                } else if self.feet_in_water {
                    SWIM_SPEED
                } else if self.sprinting {
                    SPRINT_SPEED
                } else {
                    self.stance.speed()
                };
                let accel = if self.on_ground {
                    12.0
                } else if self.feet_in_water {
                    5.0
                } else if self.feet_in_lava {
                    4.0
                } else {
                    2.5
                };
                let a = 1.0 - (-accel * h).exp();
                self.vx += (mx * speed - self.vx) * a;
                self.vz += (mz * speed - self.vz) * a;

                if self.feet_in_water {
                    if let Some((cx, cz)) = fluid_current(
                        world,
                        self.x.floor() as i32,
                        self.y.floor() as i32,
                        self.z.floor() as i32,
                        block::WATER,
                    ) {
                        self.vx += cx * 9.0 * h;
                        self.vz += cz * 9.0 * h;
                    }
                    // Float at breathing height. Diving is deliberate, and releasing
                    // the controls at depth lets the player hover beside a reef.
                    let x = self.x.floor() as i32;
                    let z = self.z.floor() as i32;
                    let feet = (self.y + 0.1).floor() as i32;
                    let top = if crate::block_ids::is_water(world.get_block(x, feet + 1, z)) {
                        feet + 1
                    } else {
                        feet
                    };
                    let surface = top as f32
                        + crate::water::fluid_top_height(
                            block::WATER,
                            world.get_meta(x, top, z),
                            false,
                        );
                    let target = if input.descend {
                        -3.2
                    } else if self.eye_in_water {
                        if input.jump {
                            3.8
                        } else {
                            0.
                        }
                    } else if self.on_ground && !input.jump {
                        -1.0
                    } else if input.jump && top == feet {
                        4.0
                    } else {
                        ((surface + 0.19 - self.eye_y() as f32) * 6.).clamp(-3., 3.)
                    };
                    self.vy += (target - self.vy) * (1. - (-12. * h).exp());
                    self.vy = self.vy.clamp(-3.2, 4.0);
                } else if self.feet_in_lava {
                    if let Some((cx, cz)) = fluid_current(
                        world,
                        self.x.floor() as i32,
                        self.y.floor() as i32,
                        self.z.floor() as i32,
                        block::LAVA,
                    ) {
                        self.vx += cx * 4.5 * h;
                        self.vz += cz * 4.5 * h;
                    }
                    self.vy -= 9.0 * h;
                    if input.jump {
                        self.vy += 28.0 * h;
                    }
                    self.vy = self.vy.clamp(-2.0, 2.5);
                } else {
                    self.vy = (self.vy - GRAVITY * h).max(-40.0);
                    if self.on_ground
                        && self.stance != Stance::Prone
                        && (input.jump
                            || (input.auto_jump
                                && self.height == P_HEIGHT
                                && self.stance == Stance::Standing
                                && ml > 1e-4
                                && self.can_jump_step(world, mx, mz)))
                    {
                        self.vy = JUMP_V;
                        self.on_ground = false;
                    }
                }

                let pre_vy = self.vy;
                let was_ground = self.on_ground;
                let guard_edge =
                    input.descend && was_ground && !self.feet_in_water && !self.feet_in_lava;
                let hit_wall = self.move_and_collide(world, h, guard_edge, mobs);
                if hit_wall && input.jump && (self.feet_in_water || self.feet_in_lava) {
                    self.vy = if self.feet_in_water { 8.5 } else { 7.5 };
                }

                if !was_ground && self.on_ground && pre_vy < -10.0 && !self.feet_in_water {
                    let mult = if self.feet_in_lava { 0.5 } else { 1.0 };
                    let impact = ((pre_vy * pre_vy) / 60.0 - 3.0) * mult;
                    if impact > 0.5 {
                        self.damage(impact.floor() as i32, false);
                    }
                }
            }

            if self.mode != GameMode::Spectator && self.y < -16.0 {
                self.respawn();
            }
        }

        // Survival vitals: oxygen, lava/fire, natural regen
        if self.mode == GameMode::Survival && self.hp > 0 {
            if self.eye_in_water {
                self.air = (self.air - dt).max(0.0);
                if self.air <= 0.0 {
                    self.drown_tick += dt;
                    if self.drown_tick >= 1.0 {
                        self.drown_tick -= 1.0;
                        self.damage(2, true);
                    }
                }
            } else {
                self.air = (self.air + dt * 4.0).min(self.air_max);
                self.drown_tick = 0.0;
            }

            if self.feet_in_lava || self.eye_in_lava {
                self.fire_timer = 6.0;
                self.lava_tick += dt;
                if self.lava_tick >= 0.5 {
                    self.lava_tick -= 0.5;
                    self.damage(4, false);
                }
            } else {
                self.lava_tick = 0.0;
                if self.feet_in_water || self.eye_in_water {
                    self.fire_timer = 0.0;
                } else if self.fire_timer > 0.0 {
                    self.fire_timer = (self.fire_timer - dt).max(0.0);
                    self.fire_tick += dt;
                    if self.fire_tick >= 1.0 {
                        self.fire_tick -= 1.0;
                        self.damage(1, true);
                    }
                } else {
                    self.fire_tick = 0.0;
                }
            }

            if self.hp < self.max_hp && self.fire_timer <= 0.0 && !self.feet_in_lava {
                self.regen_timer += dt;
                if self.regen_timer >= 4.0 {
                    self.regen_timer -= 4.0;
                    self.hp = (self.hp + 1).min(self.max_hp);
                }
            }
        }

        has_planet_space && self.flying && self.y >= HANDOFF_ALTITUDE as f32
    }

    /// Look ahead to where the feet will be when a normal jump clears one block.
    /// Test the player's full width so corners, fences and low ceilings still collide.
    fn can_jump_step(&self, world: &World, mx: f32, mz: f32) -> bool {
        let speed = self.vx * mx + self.vz * mz;
        if speed <= 0.0 {
            return false;
        }
        let distance = (speed.min(SPRINT_SPEED) * 0.18).max(0.2);
        let steps = (distance / HALF_W).ceil() as i32;
        let blocked = |index: i32, bottom: f32, top: f32| {
            let d = distance * index as f32 / steps as f32;
            let (x, z) = (self.x + mx * d, self.z + mz * d);
            aabb_blocked(
                world,
                x - HALF_W,
                self.y + bottom,
                z - HALF_W,
                x + HALF_W,
                self.y + top,
                z + HALF_W,
            )
        };
        for i in 1..=steps {
            if blocked(i, 0., 1.) {
                // The landing footprint and the path up to it must both be clear.
                return !(0..=i).any(|j| blocked(j, 1., 1. + P_HEIGHT));
            }
        }
        false
    }

    /// Follow shallow differences in snow depth without walking through a low ceiling.
    fn snow_step(&self, world: &World, x: f32, z: f32, max_rise: f32) -> Option<f32> {
        let y = self.y.floor() as i32;
        let mut top = self.y;
        let cells = |v: f32| (v - HALF_W).floor() as i32..(v + HALF_W).ceil() as i32;
        for bz in cells(z) {
            for bx in cells(x) {
                let height = match world.get_block(bx, y, bz) {
                    block::SNOW_LAYER => snow_collision_height(world.get_meta(bx, y, bz)),
                    block::SNOW => 1.,
                    _ => continue,
                };
                top = top.max(y as f32 + height);
            }
        }
        let rise = top - self.y;
        (rise > 0.
            && rise <= max_rise
            && !Self::blocked_at(world, self.x, self.y + self.height, self.z, rise)
            && !Self::blocked_at(world, x, top, z, self.height))
        .then_some(top)
    }

    fn move_and_collide(
        &mut self,
        world: &World,
        dt: f32,
        guard_edge: bool,
        mobs: &mut [Mob],
    ) -> bool {
        // Holding Shift lets builders back up to an edge and still slide along it.
        let landing = |p: &Self, x, z| {
            if Self::blocked_at(world, x, p.y, z, p.height) {
                return if p.on_ground && !p.flying {
                    p.snow_step(world, x, z, 0.5)
                } else {
                    None
                };
            }
            (!guard_edge || Self::blocked_at(world, x, p.y - 0.6, z, 0.6)).then_some(p.y)
        };
        let mut hit_wall = false;
        let nx = self.x + self.vx * dt;
        if let Some(y) = landing(self, nx, self.z) {
            let x = self.push_animals(world, mobs, nx, true, dt);
            if x != nx && dt > 0. {
                self.vx = (x - self.x) / dt;
            }
            self.x = x;
            self.y = y;
        } else {
            self.vx = 0.0;
            hit_wall = true;
        }

        let nz = self.z + self.vz * dt;
        if let Some(y) = landing(self, self.x, nz) {
            let z = self.push_animals(world, mobs, nz, false, dt);
            if z != nz && dt > 0. {
                self.vz = (z - self.z) / dt;
            }
            self.z = z;
            self.y = y;
        } else {
            self.vz = 0.0;
            hit_wall = true;
        }

        let ny = self.y + self.vy * dt;
        let landing_y = self.limit_vertical_by_animals(mobs, ny);
        if !Self::blocked_at(world, self.x, landing_y, self.z, self.height) {
            self.y = landing_y;
            self.on_ground = landing_y > ny;
            if landing_y != ny {
                self.vy = 0.;
            }
        } else {
            if self.vy < 0.0 {
                self.on_ground = true;
            }
            self.vy = 0.0;
        }
        hit_wall
    }

    /// Computes mining speed multiplier and whether the block will drop items.
    pub fn mining_rate(&self, block_id: u8) -> (f32, bool) {
        let def = block_def(block_id);
        let held = self.inventory.slots[self.selected_slot]
            .as_ref()
            .and_then(|s| item_def(s.id));
        let (tool, tier) = held.map(|d| (d.tool, d.tier as usize)).unwrap_or((None, 0));

        let (mult, harvest) = if def.min_tier > 0 {
            if tool == Some(ToolKind::Pickaxe) && tier >= def.min_tier as usize {
                (TOOL_SPEED[tier.min(4)], true)
            } else {
                (0.3, false)
            }
        } else {
            let match_tool = matches!(
                (def.mat, tool),
                (Some(MaterialKind::Stone), Some(ToolKind::Pickaxe))
                    | (Some(MaterialKind::Wood), Some(ToolKind::Axe))
                    | (Some(MaterialKind::Dirt), Some(ToolKind::Shovel))
            );
            (
                if match_tool {
                    TOOL_SPEED[tier.min(4)]
                } else {
                    1.0
                },
                true,
            )
        };
        let sub = if self.eye_in_water {
            if self.on_ground {
                0.2
            } else {
                0.04
            }
        } else {
            1.0
        };
        (mult * sub, harvest)
    }

    pub fn consume_held_durability(&mut self) {
        if self.mode != GameMode::Survival {
            return;
        }
        if let Some(s) = self.inventory.slots[self.selected_slot].as_mut() {
            if let Some(d) = s.dur.as_mut() {
                if *d <= 1 {
                    self.inventory.slots[self.selected_slot] = None;
                } else {
                    *d -= 1;
                }
            }
        }
    }

    pub fn block_intersects_player(&self, bx: i32, by: i32, bz: i32) -> bool {
        let fx = bx as f32;
        let fy = by as f32;
        let fz = bz as f32;
        self.x + HALF_W > fx
            && self.x - HALF_W < fx + 1.0
            && self.y + self.height > fy
            && self.y < fy + 1.0
            && self.z + HALF_W > fz
            && self.z - HALF_W < fz + 1.0
    }

    /// Computes facing meta `0..3` from player yaw for stairs/chests/doors/signs.
    pub fn facing_meta(&self) -> u8 {
        let d = look_vector(self.yaw as f64, 0.0);
        if d.x.abs() > d.z.abs() {
            if d.x > 0.0 {
                3
            } else {
                1
            }
        } else if d.z > 0.0 {
            0
        } else {
            2
        }
    }

    /// Report misses separately from blocked growth for the in-game feedback.
    pub fn try_bone_meal(&mut self, world: &mut World, hit: RayHit) -> Option<BoneMealResult> {
        if self.mode == GameMode::Spectator
            || self.inventory.slots[self.selected_slot].as_ref()?.id
                != crate::block_ids::item::BONE_MEAL
        {
            return None;
        }
        let result = world.fertilize((hit.bx, hit.by, hit.bz), self)?;
        if result != BoneMealResult::Blocked && self.mode == GameMode::Survival {
            self.consume_one_held();
        }
        Some(result)
    }

    /// Places or uses the held item against `hit`. Returns `true` if action succeeded.
    pub fn interact_or_place(&mut self, world: &mut World, hit: RayHit, sneak: bool) -> bool {
        if self.mode == GameMode::Spectator {
            return false;
        }
        let target_id = world.get_block(hit.bx, hit.by, hit.bz);
        let target_def = block_def(target_id);

        // Right-click block interactions (unless sneaking)
        if !sneak {
            if target_id == block::LAMP_OFF {
                world.set_block(hit.bx, hit.by, hit.bz, block::LAMP_ON, 0);
                return true;
            }
            if target_id == block::LAMP_ON {
                world.set_block(hit.bx, hit.by, hit.bz, block::LAMP_OFF, 0);
                return true;
            }
            if matches!(
                target_def.shape,
                Some(ShapeKind::Door | ShapeKind::Trapdoor | ShapeKind::FenceGate)
            ) {
                let m = world.get_meta(hit.bx, hit.by, hit.bz) ^ 4;
                world.set_block(hit.bx, hit.by, hit.bz, target_id, m);
                // Sync upper/lower door half
                if target_def.shape == Some(ShapeKind::Door) {
                    if world.get_block(hit.bx, hit.by + 1, hit.bz) == target_id {
                        let um = (world.get_meta(hit.bx, hit.by + 1, hit.bz) & !4) | (m & 4);
                        world.set_block(hit.bx, hit.by + 1, hit.bz, target_id, um);
                    } else if world.get_block(hit.bx, hit.by - 1, hit.bz) == target_id {
                        let lm = (world.get_meta(hit.bx, hit.by - 1, hit.bz) & !4) | (m & 4);
                        world.set_block(hit.bx, hit.by - 1, hit.bz, target_id, lm);
                    }
                }
                return true;
            }
        }

        let Some(held_id) = self.inventory.slots[self.selected_slot]
            .as_ref()
            .map(|s| s.id)
        else {
            return false;
        };

        if let Some(dye) = crate::dyes::Dye::from_item(held_id) {
            let Some(dyed) = dye.apply(target_id) else {
                return false;
            };
            world.set_block(hit.bx, hit.by, hit.bz, dyed, 0);
            if self.mode == GameMode::Survival {
                self.consume_one_held();
            }
            return true;
        }

        // Eating food
        if let Some(idef) = item_def(held_id) {
            if idef.food > 0 {
                return self.eat_held();
            }
            // Hoe -> farmland
            if idef.tool == Some(ToolKind::Hoe)
                && (is_grass_like_block(target_id) || target_id == block::DIRT)
                && world.get_block(hit.bx, hit.by + 1, hit.bz) == block::AIR
            {
                world.set_block(hit.bx, hit.by, hit.bz, block::FARMLAND, 0);
                self.consume_held_durability();
                return true;
            }
            if idef.bucket {
                let (x, y, z) = (hit.bx + hit.nx, hit.by + hit.ny, hit.bz + hit.nz);
                if !(0..HEIGHT).contains(&y) {
                    return false;
                }
                let cur = world.get_block(x, y, z);
                let source = world.get_meta(x, y, z) & 15 == 0;
                let next = if let Some(liquid) = idef.bucket_liquid {
                    let replacement = match (liquid, cur) {
                        (block::WATER, block::LAVA) => {
                            if source {
                                block::OBSIDIAN
                            } else {
                                block::COBBLE
                            }
                        }
                        (block::LAVA, b) if crate::block_ids::is_water(b) => {
                            if source {
                                block::STONE
                            } else {
                                block::COBBLE
                            }
                        }
                        _ if cur == liquid || is_water_replaceable(cur) => liquid,
                        _ => return false,
                    };
                    world.set_block(x, y, z, replacement, 0);
                    idef.bucket_empty
                } else {
                    let filled = match cur {
                        b if source && crate::block_ids::is_water(b) => idef.bucket_water_id,
                        block::LAVA if source && idef.can_hold_lava => idef.bucket_lava_id,
                        _ => None,
                    };
                    if filled.is_none() {
                        return false;
                    }
                    world.set_block(x, y, z, block::AIR, 0);
                    filled
                };
                self.inventory.slots[self.selected_slot] =
                    next.map(|id| crate::blocks::ItemStack::new(id, 1, None));
                return true;
            }
            // Seeds on farmland
            if held_id == crate::block_ids::item::SEEDS
                && target_id == block::FARMLAND
                && world.get_block(hit.bx, hit.by + 1, hit.bz) == block::AIR
            {
                world.set_block(hit.bx, hit.by + 1, hit.bz, block::CROP1, 0);
                if self.mode == GameMode::Survival {
                    self.consume_one_held();
                }
                return true;
            }
            if held_id == crate::block_ids::item::BONE_MEAL {
                return self
                    .try_bone_meal(world, hit)
                    .is_some_and(|r| r != BoneMealResult::Blocked);
            }
            return false;
        }

        // Placeable block
        if held_id == 0 || !crate::block_ids::is_block_id(held_id) {
            return false;
        }
        let bid = held_id as u8;
        let bdef = block_def(bid);
        let px = hit.bx + hit.nx;
        let py = hit.by + hit.ny;
        let pz = hit.bz + hit.nz;
        if !(1..HEIGHT - 1).contains(&py) {
            return false;
        }

        if bid == block::SNOW_LAYER {
            let pos = if target_id == block::SNOW_LAYER {
                (hit.bx, hit.by, hit.bz)
            } else {
                (px, py, pz)
            };
            if !world.add_snow_layer(pos, self) {
                return false;
            }
            if self.mode == GameMode::Survival {
                self.consume_one_held();
            }
            self.swing_timer = 1.0;
            return true;
        }

        let existing = world.get_block(px, py, pz);
        if existing != block::AIR && existing != block::WATER && existing != block::LAVA {
            return false;
        }
        if bid == block::TALL_GRASS && existing != block::AIR {
            return false;
        }
        if crate::block_ids::waterlogged(bid)
            && (existing != block::WATER || world.get_meta(px, py, pz) != 0)
        {
            return false;
        }
        if crate::block_ids::is_floating_plant(bid)
            && (existing != block::AIR || world.get_meta(px, py - 1, pz) != 0)
        {
            return false;
        }
        if bdef.solid && self.block_intersects_player(px, py, pz) {
            return false;
        }
        let meta = match bdef.shape {
            _ if bid == block::TORCH => {
                let Some(meta) = torch_meta(hit.nx, hit.ny, hit.nz) else {
                    return false;
                };
                meta
            }
            Some(
                ShapeKind::Stairs
                | ShapeKind::FenceGate
                | ShapeKind::Door
                | ShapeKind::Trapdoor
                | ShapeKind::Chest
                | ShapeKind::Barrel
                | ShapeKind::Sign,
            ) => self.facing_meta(),
            Some(ShapeKind::Slab) if hit.ny < 0 => 8,
            _ => 0,
        };
        if !world.has_support_with_meta(bid, (px, py, pz), meta) {
            return false;
        }

        if bdef.shape == Some(ShapeKind::Door) {
            if world.get_block(px, py + 1, pz) != block::AIR {
                return false;
            }
            world.set_block(px, py, pz, bid, meta);
            world.set_block(px, py + 1, pz, bid, meta | 8);
        } else {
            world.set_block(px, py, pz, bid, meta);
        }

        if is_leaves_block(bid) {
            world
                .persistent_leaves
                .insert(world.canonical_pos(px, py, pz));
        }

        if self.mode == GameMode::Survival {
            self.consume_one_held();
        }
        self.swing_timer = 1.0;
        true
    }

    pub fn eat_held(&mut self) -> bool {
        if self.mode == GameMode::Spectator {
            return false;
        }
        let Some(food) = self.inventory.slots[self.selected_slot]
            .as_ref()
            .and_then(|s| item_def(s.id))
            .filter(|d| d.food > 0)
        else {
            return false;
        };
        if !self.heal(food.food as i32) {
            return false;
        }
        if self.mode == GameMode::Survival {
            self.consume_one_held();
        }
        true
    }

    pub fn consume_one_held(&mut self) {
        if let Some(s) = self.inventory.slots[self.selected_slot].as_mut() {
            if s.count <= 1 {
                self.inventory.slots[self.selected_slot] = None;
            } else {
                s.count -= 1;
            }
        }
    }
}

/// DDA voxel raycast up to `max_dist` blocks.
pub fn raycast_block(
    world: &World,
    origin: [f32; 3],
    dir: [f32; 3],
    max_dist: f32,
) -> Option<RayHit> {
    raycast(world, origin, dir, max_dist, RayTarget::Block)
}

/// Check line of sight to an animal even when it is standing in tall grass
/// or swimming among water plants.
pub fn raycast_solid(
    world: &World,
    origin: [f32; 3],
    dir: [f32; 3],
    max_dist: f32,
) -> Option<RayHit> {
    raycast(world, origin, dir, max_dist, RayTarget::Solid)
}

/// Return the nearest source cell, looking through falling/flowing liquid but
/// never through solid terrain. No solid bottom needs to be within reach.
pub fn raycast_source(
    world: &World,
    origin: [f32; 3],
    dir: [f32; 3],
    max_dist: f32,
) -> Option<RayHit> {
    raycast(world, origin, dir, max_dist, RayTarget::Source)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RayTarget {
    Block,
    Solid,
    Source,
}

fn raycast(
    world: &World,
    origin: [f32; 3],
    dir: [f32; 3],
    max_dist: f32,
    target: RayTarget,
) -> Option<RayHit> {
    let mut bx = origin[0].floor() as i32;
    let mut by = origin[1].floor() as i32;
    let mut bz = origin[2].floor() as i32;

    let step_x = if dir[0] >= 0.0 { 1 } else { -1 };
    let step_y = if dir[1] >= 0.0 { 1 } else { -1 };
    let step_z = if dir[2] >= 0.0 { 1 } else { -1 };

    let t_delta_x = if dir[0].abs() < 1e-8 {
        f32::INFINITY
    } else {
        (1.0 / dir[0]).abs()
    };
    let t_delta_y = if dir[1].abs() < 1e-8 {
        f32::INFINITY
    } else {
        (1.0 / dir[1]).abs()
    };
    let t_delta_z = if dir[2].abs() < 1e-8 {
        f32::INFINITY
    } else {
        (1.0 / dir[2]).abs()
    };

    let mut t_max_x = if dir[0] > 0.0 {
        ((bx + 1) as f32 - origin[0]) * t_delta_x
    } else if dir[0] < 0.0 {
        (origin[0] - bx as f32) * t_delta_x
    } else {
        f32::INFINITY
    };
    let mut t_max_y = if dir[1] > 0.0 {
        ((by + 1) as f32 - origin[1]) * t_delta_y
    } else if dir[1] < 0.0 {
        (origin[1] - by as f32) * t_delta_y
    } else {
        f32::INFINITY
    };
    let mut t_max_z = if dir[2] > 0.0 {
        ((bz + 1) as f32 - origin[2]) * t_delta_z
    } else if dir[2] < 0.0 {
        (origin[2] - bz as f32) * t_delta_z
    } else {
        f32::INFINITY
    };

    let mut nx = 0;
    let mut ny = 0;
    let mut nz = 0;
    let mut dist = 0.0;

    for _ in 0..96 {
        if dist > max_dist {
            return None;
        }
        let id = world.get_block(bx, by, bz);
        let id = if (crate::block_ids::is_log_block(id) || id == block::TORCH)
            && world.selection_bounds((bx, by, bz), id).is_some_and(|b| {
                !b.intersects_ray(
                    [
                        origin[0] - bx as f32,
                        origin[1] - by as f32,
                        origin[2] - bz as f32,
                    ],
                    dir,
                    max_dist,
                )
            }) {
            block::AIR
        } else {
            id
        };
        let id = if target == RayTarget::Source && crate::block_ids::waterlogged(id) {
            block::WATER
        } else {
            id
        };
        let liquid = matches!(id, block::WATER | block::LAVA);
        let hit = match target {
            RayTarget::Block => id != block::AIR && !liquid,
            RayTarget::Solid => block_def(id).solid,
            RayTarget::Source => {
                if !liquid && !is_water_replaceable(id) {
                    return None;
                }
                liquid && world.get_meta(bx, by, bz) & 15 == 0
            }
        };
        if hit {
            return Some(RayHit {
                bx,
                by,
                bz,
                nx,
                ny,
                nz,
                block_id: id,
            });
        }
        if t_max_x < t_max_y && t_max_x < t_max_z {
            bx += step_x;
            dist = t_max_x;
            t_max_x += t_delta_x;
            nx = -step_x;
            ny = 0;
            nz = 0;
        } else if t_max_y < t_max_z {
            by += step_y;
            dist = t_max_y;
            t_max_y += t_delta_y;
            nx = 0;
            ny = -step_y;
            nz = 0;
        } else {
            bz += step_z;
            dist = t_max_z;
            t_max_z += t_delta_z;
            nx = 0;
            ny = 0;
            nz = -step_z;
        }
    }
    None
}
