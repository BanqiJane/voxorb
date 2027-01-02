//! Embedded Vorbis assets. Each clip is registered once, including in standalone builds.
use super::{Cue, TreeSound};
use bevy::prelude::*;
use std::collections::HashMap;
use voxorb_core::{
    block_ids::{block::*, is_glass_block, is_grass_like_block, is_plant_block},
    blocks::{block_def, MaterialKind},
    mobs::MobKind,
};

macro_rules! clips {
    ($($id:ident => $file:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(super) enum Clip { $($id),+ }
        const CLIPS: &[(Clip, &[u8])] = &[$(
            (Clip::$id, include_bytes!(concat!("../../assets/audio/", $file, ".ogg"))),
        )+];
    };
}

clips! {
    Day => "day", Night => "night", Orbit => "orbit",
    Wind => "wind", Rain => "rain", Waves => "waves", Deep => "deep", Engine => "engine",
    Thunder => "thunder", Splash => "splash", Paddle => "paddle", Swim => "swim",
    Jump => "jump", Hit => "hit",
    Hurt => "hurt", Eat => "eat", Pickup => "pickup", Craft => "craft",
    Open => "open", Close => "close", Select => "select", Travel => "travel",
    StepStone => "step_stone", TapStone => "tap_stone", BreakStone => "break_stone",
    StepWood => "step_wood", TapWood => "tap_wood", BreakWood => "break_wood",
    StepSoil => "step_soil", TapSoil => "tap_soil", BreakSoil => "break_soil",
    StepGrass => "step_grass", TapGrass => "tap_grass", BreakGrass => "break_grass",
    PluckGrass => "pluck_grass", PluckGrassAlt => "pluck_grass_alt",
    TreeCrack => "tree_crack", TreeCrown => "tree_crown", TreeImpact => "tree_impact",
    StepSand => "step_sand", TapSand => "tap_sand", BreakSand => "break_sand",
    StepGlass => "step_glass", TapGlass => "tap_glass", BreakGlass => "break_glass",
    Pig => "pig", PigHurt => "pig_hurt",
    Sheep => "sheep", SheepHurt => "sheep_hurt",
    Cow => "cow", CowHurt => "cow_hurt",
    Chicken => "chicken", ChickenHurt => "chicken_hurt",
    Duck => "duck", DuckHurt => "duck_hurt",
    Goose => "goose", GooseHurt => "goose_hurt",
    Frog => "frog", FrogPair => "frog_pair", FrogTrill => "frog_trill",
    FrogShort => "frog_short", FrogHurt => "frog_hurt",
    Tadpole => "tadpole", TadpoleHurt => "tadpole_hurt",
    Fish => "fish", FishHurt => "fish_hurt",
    Squid => "squid", SquidHurt => "squid_hurt",
    Turtle => "turtle", TurtleHurt => "turtle_hurt",
    Dolphin => "dolphin", DolphinHurt => "dolphin_hurt",
    Whale => "whale", WhaleHurt => "whale_hurt",
    Zombie => "zombie", ZombieHurt => "zombie_hurt",
}

#[derive(Resource, Deref)]
pub(super) struct Bank(HashMap<Clip, Handle<AudioSource>>);

impl FromWorld for Bank {
    fn from_world(world: &mut World) -> Self {
        let mut assets = world.resource_mut::<Assets<AudioSource>>();
        Self(
            CLIPS
                .iter()
                .map(|&(clip, bytes)| {
                    (
                        clip,
                        assets.add(AudioSource {
                            bytes: bytes.into(),
                        }),
                    )
                })
                .collect(),
        )
    }
}

use Clip::*;

fn voice(kind: MobKind) -> (Clip, Clip) {
    match kind {
        MobKind::Pig => (Pig, PigHurt),
        MobKind::Sheep => (Sheep, SheepHurt),
        MobKind::Cow => (Cow, CowHurt),
        MobKind::Chicken => (Chicken, ChickenHurt),
        MobKind::Duck => (Duck, DuckHurt),
        MobKind::Goose => (Goose, GooseHurt),
        MobKind::Frog => (Frog, FrogHurt),
        MobKind::Tadpole => (Tadpole, TadpoleHurt),
        MobKind::Fish(_) => (Fish, FishHurt),
        MobKind::Squid => (Squid, SquidHurt),
        MobKind::SeaTurtle => (Turtle, TurtleHurt),
        MobKind::Dolphin => (Dolphin, DolphinHurt),
        MobKind::Whale => (Whale, WhaleHurt),
        MobKind::Zombie => (Zombie, ZombieHurt),
    }
}

struct Material {
    step: Clip,
    tap: Clip,
    broken: Clip,
}

fn material(id: u8) -> Material {
    let def = block_def(id);
    let (step, tap, broken) = if is_glass_block(id) || id == ICE {
        (StepGlass, TapGlass, BreakGlass)
    } else if matches!(id, SAND | RED_SAND | GRAVEL | SNOW | SNOW_LAYER | SILT) {
        (StepSand, TapSand, BreakSand)
    } else if is_grass_like_block(id) || def.foliage || def.cross || id == WOOL {
        (StepGrass, TapGrass, BreakGrass)
    } else {
        match def.mat {
            Some(MaterialKind::Wood) => (StepWood, TapWood, BreakWood),
            Some(MaterialKind::Dirt) => (StepSoil, TapSoil, BreakSoil),
            _ => (StepStone, TapStone, BreakStone),
        }
    };
    Material { step, tap, broken }
}

impl Cue {
    /// Clip, relative gain and playback rate. Keep interface pitches in tune.
    pub(super) fn sample(self, variation: f32) -> (Clip, f32, f32) {
        match self {
            Self::Step(id, gain) => (material(id).step, gain, 0.95 * variation),
            Self::Mine(id) => (material(id).tap, 0.39, 0.92 * variation),
            Self::Use(LAMP_OFF | LAMP_ON) | Self::Select => (Select, 0.17, 1.0),
            Self::Place(id) | Self::Use(id) => (material(id).tap, 0.53, 0.78 * variation),
            Self::Board => Self::Place(PLANKS).sample(variation),
            Self::Shear => Self::Break(WOOL).sample(variation),
            Self::Break(id) if is_plant_block(id) => {
                let clip = if variation < 1. {
                    PluckGrass
                } else {
                    PluckGrassAlt
                };
                (clip, 0.48, 0.94 * variation)
            }
            Self::Break(id) => (material(id).broken, 0.86, variation),
            Self::Tree {
                sound, duration, ..
            } => {
                // The recordings follow a 1.5 s fall. Larger trees fall more
                // slowly and resonate lower, but the impact has its own tail.
                let size = (duration / 1.5).clamp(0.72, 1.4);
                let speed = 1. / size;
                let gain = size.min(1.15);
                match sound {
                    TreeSound::Crack => (TreeCrack, 0.70 * gain, speed),
                    TreeSound::Crown => (TreeCrown, 0.53 * gain, speed),
                    TreeSound::Impact => (TreeImpact, 0.86 * gain, speed.sqrt() * variation),
                }
            }
            Self::Splash => (Splash, 0.45, variation),
            Self::Paddle => (Paddle, 0.30, variation),
            Self::Swim => (Swim, 0.32, variation),
            Self::Jump => (Jump, 0.30, 0.93 * variation),
            Self::Hit => (Hit, 0.43, 0.90 * variation),
            Self::Call(v) if v.kind == MobKind::Frog => {
                // Use the four quarters of the listener's 0.93..1.07 variation.
                // Let the recording supply most of the pitch and rhythm changes.
                let clip = if variation < 0.965 {
                    FrogShort
                } else if variation < 1. {
                    FrogPair
                } else if variation < 1.035 {
                    Frog
                } else {
                    FrogTrill
                };
                (clip, 0.56, 1. + (variation - 1.) * 0.25)
            }
            Self::Call(v) => (voice(v.kind).0, 0.80, v.pitch() * variation),
            Self::MobHurt(v) => (voice(v.kind).1, 0.63, v.pitch() * variation),
            Self::Hurt => (Hurt, 0.88, variation),
            Self::Eat => (Eat, 0.50, variation),
            Self::Pickup => (Pickup, 0.31, 1.0),
            Self::Craft => (Craft, 0.50, 1.0),
            Self::Open => (Open, 0.30, 1.0),
            Self::Close => (Close, 0.25, 1.0),
            Self::Travel => (Travel, 0.55, 1.0),
            Self::Thunder(gain) => (Thunder, gain, variation),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Source;

    fn samples(clip: Clip) -> Vec<f32> {
        let bytes = CLIPS.iter().find(|(id, _)| *id == clip).unwrap().1;
        AudioSource {
            bytes: bytes.into(),
        }
        .decoder()
        .map(|x| x as f32 / 32768.)
        .collect()
    }

    #[test]
    fn all_embedded_clips_decode_with_headroom() {
        for &(clip, bytes) in CLIPS {
            let decoder = AudioSource {
                bytes: bytes.into(),
            }
            .decoder();
            assert_eq!(decoder.sample_rate(), 32000);
            let peak = decoder.map(i16::unsigned_abs).max().unwrap();
            assert!((1000..32000).contains(&peak), "{clip:?} peak {peak}");
        }
    }

    #[test]
    fn rain_has_no_prominent_short_whistles() {
        // In 16 ms windows a pitched drop correlates strongly with itself
        // one period later. Check each channel for periods around 700–4000 Hz.
        let rain = samples(Rain);
        for channel in 0..2 {
            let mono: Vec<_> = rain.iter().skip(channel).step_by(2).copied().collect();
            for frame in mono.as_chunks::<512>().0 {
                let power: f32 = frame.iter().map(|x| x * x).sum();
                for lag in 8..=46 {
                    let correlation: f32 =
                        frame.iter().zip(&frame[lag..]).map(|(a, b)| a * b).sum();
                    assert!(correlation <= 0.45 * power, "pitched rain at lag {lag}");
                }
            }
        }
    }

    #[test]
    fn movement_and_tool_clips_keep_peaks_and_high_frequencies_in_check() {
        for clip in [
            Jump,
            Swim,
            Paddle,
            Splash,
            StepGrass,
            StepGlass,
            StepSand,
            StepStone,
            StepWood,
            StepSoil,
            TapGrass,
            TapGlass,
            TapSand,
            TapStone,
            TapWood,
            TapSoil,
            PluckGrass,
            PluckGrassAlt,
        ] {
            let samples = samples(clip);
            assert!(samples.iter().all(|x| x.abs() < 0.52), "{clip:?} peak");
            // First differences emphasize the harsh upper band at our fixed 32 kHz.
            let power: f32 = samples.iter().map(|x| x * x).sum();
            let treble: f32 = samples.windows(2).map(|s| (s[1] - s[0]).powi(2)).sum();
            let limit: f32 = match clip {
                Paddle | Splash => 0.13,
                PluckGrass | PluckGrassAlt => 0.20,
                _ => 0.14,
            };
            assert!(treble < limit.powi(2) * power, "{clip:?} treble");
        }
    }

    #[test]
    fn each_creature_has_distinct_call_and_reaction_clips() {
        use voxorb_core::mobs::{FishSpecies, PASSIVE_KINDS};
        let mut clips = std::collections::HashSet::new();
        for kind in PASSIVE_KINDS.into_iter().chain([
            MobKind::Frog,
            MobKind::Tadpole,
            MobKind::Fish(FishSpecies::Carp),
            MobKind::Squid,
            MobKind::SeaTurtle,
            MobKind::Dolphin,
            MobKind::Whale,
            MobKind::Zombie,
        ]) {
            let (call, reaction) = voice(kind);
            assert!(clips.insert(call) && clips.insert(reaction), "{kind:?}");
        }
    }

    #[test]
    fn frog_calls_vary_by_recording_with_little_pitch_shift() {
        let frog = voxorb_core::mobs::Mob::new(1, MobKind::Frog, 0., 0., 0., 0.);
        let call = Cue::Call((&frog).into());
        let clips = [0.94, 0.98, 1., 1.06].map(|v| {
            let (clip, gain, speed) = call.sample(v);
            assert!(gain < 0.8 && (0.98..1.02).contains(&speed));
            assert!(samples(clip).iter().all(|x| x.abs() < 0.52));
            clip
        });
        assert_eq!(clips, [FrogShort, FrogPair, Frog, FrogTrill]);
    }

    #[test]
    fn variants_follow_their_material() {
        assert_eq!(Cue::Break(TALL_GRASS).sample(0.95).0, PluckGrass);
        assert_eq!(Cue::Break(TALL_GRASS).sample(1.05).0, PluckGrassAlt);
        assert_eq!(Cue::Break(GRASS).sample(1.).0, BreakGrass);
        assert_eq!(Cue::Break(BIRCH_LOG).sample(1.).0, BreakWood);
        assert_eq!(material(BIRCH_LOG).tap, TapWood);
        assert_eq!(material(STAINED_GLASS_FIRST).broken, BreakGlass);
        assert_eq!(material(SNOW_LAYER).step, StepSand);
        assert_eq!(material(SAVANNA_GRASS).step, StepGrass);
        assert_eq!(material(DIRT).step, StepSoil);
        assert_eq!(material(COBBLE).step, StepStone);
    }
}
