//! Short, local creature sounds. No audio timers or random draws in the simulation.
use super::Cue;
use crate::state::{GameSession, SceneMode};
use bevy::prelude::*;
use voxorb_core::{
    boats::Passenger,
    mobs::{mob_spec, Mob, MobKind},
};

/// Capture the emitter before a lethal hit or a swap-remove can erase it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Voice {
    pub kind: MobKind,
    id: Option<u64>,
    young: bool,
    pub(super) pos: Vec3,
}

impl From<&Mob> for Voice {
    fn from(mob: &Mob) -> Self {
        Self {
            kind: mob.kind,
            id: Some(mob.id),
            young: mob.is_juvenile(),
            pos: Vec3::new(mob.x, mob.y, mob.z),
        }
    }
}

impl Voice {
    pub(super) fn pitch(self) -> f32 {
        let pitch = if matches!(self.kind, MobKind::Fish(_)) {
            // Smaller species make lighter fin flicks.
            1.45 - 0.6 * mob_spec(self.kind).width
        } else {
            1.
        };
        if self.young && self.kind != MobKind::Tadpole {
            pitch * 1.17
        } else {
            pitch
        }
    }

    pub(super) fn audibility(self, game: &GameSession, hurt: bool) -> f32 {
        if game.scene != SceneMode::Surface {
            return 0.;
        }
        let p = &game.player;
        let distance = self.pos.distance(Vec3::new(p.x, p.y, p.z));
        let range = match self.kind {
            MobKind::Whale => 48.,
            MobKind::Fish(_) | MobKind::Tadpole | MobKind::Squid | MobKind::SeaTurtle => 10.,
            _ => 24.,
        };
        let gain = ((range - distance) / (range - 3.)).clamp(0., 1.);
        if hurt || self.kind == MobKind::Frog || self.kind.is_aquatic() == p.eye_in_water {
            gain
        } else if matches!(
            self.kind,
            MobKind::Fish(_) | MobKind::Tadpole | MobKind::Squid
        ) {
            0.
        } else {
            gain * 0.22
        }
    }

    pub(super) fn interrupted(self, cues: &[Cue]) -> bool {
        self.id.is_some()
            && cues
                .iter()
                .any(|cue| matches!(cue, Cue::MobHurt(v) if v.id == self.id))
    }
}

pub(super) struct Calls {
    delay: f32,
    last: Option<MobKind>,
    seed: u32,
}

impl Default for Calls {
    fn default() -> Self {
        Self {
            delay: 1.6,
            last: None,
            seed: 3217,
        }
    }
}

impl Calls {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 16_777_216.
    }

    pub fn tick(&mut self, game: &mut GameSession, dt: f32) {
        if game
            .sounds
            .iter()
            .any(|cue| matches!(cue, Cue::MobHurt(v) if v.audibility(game, true) > 0.))
        {
            self.delay = self.delay.max(2.);
        }
        self.delay -= dt;
        if self.delay > 0. {
            return;
        }
        let roaming = game
            .mobs
            .mobs
            .iter()
            .filter(|m| m.hp > 0 && m.flash <= 0. && m.flee_timer <= 0.)
            .map(Voice::from);
        let seated = game.boats.iter().filter_map(|boat| match boat.passenger {
            Some(Passenger::Animal {
                kind,
                hp,
                juvenile_age,
                ..
            }) if hp > 0 => Some(Voice {
                kind,
                id: None,
                young: juvenile_age.is_some(),
                pos: Vec3::new(boat.x, boat.y, boat.z),
            }),
            _ => None,
        });
        // One weighted draw for the whole area, even in a crowded pen.
        let mut total = 0.;
        let mut chosen = None;
        for voice in roaming.chain(seated) {
            let gain = voice.audibility(game, false);
            let cell = voice.pos.floor().as_ivec3();
            if gain <= 0. || !game.world.cell_loaded(cell.x, cell.z) {
                continue;
            }
            let repeat = if self.last == Some(voice.kind) {
                0.25
            } else {
                1.
            };
            let weight = gain * gain * repeat;
            total += weight;
            if self.random() * total < weight {
                chosen = Some(voice);
            }
        }
        if let Some(voice) = chosen {
            game.sounds.push(Cue::Call(voice));
            self.last = Some(voice.kind);
            self.delay = 4. + self.random() * 4.;
        } else {
            self.delay = 1.;
        }
    }
}
