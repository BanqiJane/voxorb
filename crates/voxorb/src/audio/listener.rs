//! Derive continuous levels and transition sounds from the player's final pose.
use super::{voices::Calls, Clip, Cue};
use crate::state::{ActiveModal, GameSession, SceneMode, UiState};
use bevy::prelude::*;
use voxorb_core::{
    block_ids::{block, is_water},
    planet_frame::{smooth_band, HANDOFF_ALTITUDE},
    player::{GameMode, Stance},
};

#[derive(Default)]
pub(super) struct Soundscape {
    orbit: bool,
    night: bool,
    wind: f32,
    rain: f32,
    waves: f32,
    deep: f32,
    engine: f32,
}

impl Soundscape {
    pub fn new(game: &GameSession) -> Self {
        if game.scene == SceneMode::Space {
            return Self {
                orbit: true,
                engine: 0.14 + 0.58 * (game.space.speed.ln_1p() as f32 / 10.).clamp(0., 1.),
                ..default()
            };
        }
        let p = &game.player;
        let mut scene = Self {
            night: game.sun_dir.y < -0.05,
            ..default()
        };
        if p.eye_in_water {
            scene.deep = 0.59;
            return scene;
        }
        if p.in_shuttle() {
            let speed = Vec3::new(p.vx, p.vy, p.vz).length();
            scene.engine = 0.25 + 0.48 * (speed / 45.).min(1.);
        }
        if !game.current_body.config.atmosphere.has_atmosphere {
            return scene;
        }
        let [x, y, z] = p.eye_pos().map(|v| v.floor() as i32);
        let sky = game.world.get_light(x, y, z).0 as f32 / 15.;
        let air = ((HANDOFF_ALTITUDE as f32 - p.y) / 120.).clamp(0., 1.);
        let exposure = sky.powi(3) * air;
        let weather = game.weather;
        // The outer circulation still bends rain after the local cyclone
        // ends. Only independent gusts should keep the wind loop playing.
        let wind = if weather.regime.cyclone.active() {
            weather.wind
        } else {
            weather.background_wind
        };
        // The fair-weather breeze stays below 3 blocks/s. A zero target
        // lets the mixer finish its fade and pause the loop.
        scene.wind = exposure * 0.78 * smooth_band(wind.length() as f64, 3., 16.) as f32;
        if !weather.snow {
            scene.rain = 0.82 * exposure * weather.precipitation * weather.below(p.y);
        }
        // A handful of resident cells is enough to hear the shore. Never
        // generate terrain or scan down through a column for sound.
        let feet = (p.y - 0.2).floor() as i32;
        let wet = [(0, 0), (3, 0), (-3, 0), (0, 3), (0, -3)]
            .into_iter()
            .filter(|&(dx, dz)| is_water(game.world.get_block_raw(x + dx, feet, z + dz)))
            .count();
        scene.waves = if p.mounted_boat.is_some() || p.feet_in_water {
            0.47
        } else {
            0.12 * wet as f32
        };
        scene
    }

    pub fn level(&self, clip: Clip) -> f32 {
        let music = if self.orbit {
            Clip::Orbit
        } else if self.night {
            Clip::Night
        } else {
            Clip::Day
        };
        match clip {
            Clip::Wind => self.wind,
            Clip::Rain => self.rain,
            Clip::Waves => self.waves,
            Clip::Deep => self.deep,
            Clip::Engine => self.engine,
            _ if clip == music => {
                if self.deep > 0. {
                    0.48
                } else {
                    1.
                }
            }
            _ => 0.,
        }
    }
}

#[derive(Clone, Copy)]
struct Pose {
    pos: Vec3,
    grounded: bool,
    vy: f32,
    water: bool,
    hp: i32,
    walking: bool,
}

#[derive(Default)]
pub(super) struct Listener {
    previous: Option<Pose>,
    scene: Option<SceneMode>,
    menu: Option<std::mem::Discriminant<ActiveModal>>,
    slot: Option<usize>,
    distance: f32,
    strike: Option<i32>,
    thunder: Option<f32>,
    calls: Calls,
    variation: u32,
}

impl Listener {
    pub fn pitch(&mut self) -> f32 {
        // Small deterministic deviations avoid identical successive footsteps.
        self.variation = self.variation.wrapping_add(0x9e3779b9);
        0.93 + self.variation as f32 / u32::MAX as f32 * 0.14
    }

    pub fn observe(&mut self, game: &mut GameSession, ui: &UiState, scene: &Soundscape, dt: f32) {
        let menu = std::mem::discriminant(&ui.modal);
        let changed_menu = self.menu.replace(menu).is_some_and(|last| last != menu);
        let changed_slot = self
            .slot
            .replace(game.player.selected_slot)
            .is_some_and(|last| last != game.player.selected_slot);
        if self
            .scene
            .replace(game.scene)
            .is_some_and(|last| last != game.scene)
        {
            game.sounds.push(Cue::Travel);
            self.strike = None;
            self.thunder = None;
            self.calls = Calls::default();
        } else if changed_menu {
            game.sounds.push(if ui.modal == ActiveModal::None {
                Cue::Close
            } else {
                Cue::Open
            });
        } else if changed_slot && ui.modal == ActiveModal::None {
            game.sounds.push(Cue::Select);
        }

        if scene.orbit || ui.pauses_world() {
            self.previous = None;
            self.distance = 0.;
            return;
        }
        self.calls.tick(game, dt);
        let weather = game.weather;
        if scene.rain <= 0.01 {
            self.thunder = None;
        } else if weather.flash > 0.015 && self.strike != Some(weather.strike) {
            self.strike = Some(weather.strike);
            self.thunder = Some(0.8 + 1.4 * (1. - weather.storm.clamp(0., 1.)));
        }
        if let Some(delay) = &mut self.thunder {
            *delay -= dt;
            if *delay <= 0. {
                game.sounds.push(Cue::Thunder(scene.rain));
                self.thunder = None;
            }
        }

        let p = &game.player;
        // Physics samples the feet before the last movement substep. A stride
        // can finish over submerged sand on the very frame we enter the water.
        let pos = Vec3::new(p.x, p.y, p.z);
        let feet = (pos + Vec3::Y * 0.1).floor().as_ivec3();
        let now = Pose {
            pos,
            grounded: p.on_ground,
            vy: p.vy,
            water: p.feet_in_water
                || p.eye_in_water
                || (p.on_ground && is_water(game.world.get_block_raw(feet.x, feet.y, feet.z))),
            hp: p.hp,
            walking: !p.flying && p.mode != GameMode::Spectator && p.mounted_boat.is_none(),
        };
        let Some(last) = self.previous.replace(now) else {
            return;
        };
        // A lethal hit is already signalled by the respawn path.
        if now.hp > 0 && now.hp < last.hp {
            game.sounds.push(Cue::Hurt);
        }
        let delta = now.pos - last.pos;
        if !last.walking || !now.walking || delta.length() > 5. {
            self.distance = 0.;
            return;
        }
        if now.water != last.water {
            game.sounds.push(Cue::Splash);
            self.distance = 0.;
            return;
        }
        if now.water {
            // Count vertical strokes too. Crouching to dive shouldn't shorten
            // the interval between strokes as it would on foot.
            const STROKE: f32 = 2.6;
            self.distance += delta.length();
            if self.distance >= STROKE {
                self.distance %= STROKE;
                game.sounds.push(if p.eye_in_water {
                    Cue::Swim
                } else {
                    Cue::Paddle
                });
            }
            return;
        }
        if !now.grounded {
            if last.grounded && now.vy > 2. {
                game.sounds.push(Cue::Jump);
            }
            self.distance = 0.;
            return;
        }
        let landing = !last.grounded && last.vy < -3.;
        self.distance += delta.xz().length();
        let (stride, gain) = match p.stance {
            Stance::Standing if p.sprinting => (2.3, 0.57),
            Stance::Standing => (2.05, 0.43),
            Stance::Crouching => (1.5, 0.23),
            Stance::Prone => (1.1, 0.16),
        };
        if landing || self.distance >= stride {
            self.distance = if landing { 0. } else { self.distance % stride };
            let cell = (now.pos - Vec3::Y * 0.06).floor().as_ivec3();
            let id = game.world.get_block_raw(cell.x, cell.y, cell.z);
            if id != block::AIR && !is_water(id) {
                game.sounds
                    .push(Cue::Step(id, if landing { 0.60 } else { gain }));
            }
        }
    }
}
