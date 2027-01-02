//! Embedded Vorbis assets. Each clip is registered once, including in standalone builds.
use super::Cue;
use bevy::prelude::*;
use std::collections::HashMap;
use voxorb_core::{
    block_ids::{block::*, is_glass_block, is_grass_like_block},
    blocks::{block_def, MaterialKind},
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
    Thunder => "thunder", Splash => "splash", Jump => "jump", Hit => "hit",
    Hurt => "hurt", Eat => "eat", Pickup => "pickup", Craft => "craft",
    Open => "open", Close => "close", Select => "select", Travel => "travel",
    StepStone => "step_stone", TapStone => "tap_stone", BreakStone => "break_stone",
    StepWood => "step_wood", TapWood => "tap_wood", BreakWood => "break_wood",
    StepSoil => "step_soil", TapSoil => "tap_soil", BreakSoil => "break_soil",
    StepGrass => "step_grass", TapGrass => "tap_grass", BreakGrass => "break_grass",
    StepSand => "step_sand", TapSand => "tap_sand", BreakSand => "break_sand",
    StepGlass => "step_glass", TapGlass => "tap_glass", BreakGlass => "break_glass",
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
            Self::Step(id, gain) => (material(id).step, gain, variation),
            Self::Mine(id) => (material(id).tap, 0.43, 1.12 * variation),
            Self::Place(id) => (material(id).tap, 0.67, 0.83 * variation),
            Self::Break(id) => (material(id).broken, 0.86, variation),
            Self::Splash => (Splash, 0.67, variation),
            Self::Paddle => (Splash, 0.35, 0.81 * variation),
            Self::Jump => (Jump, 0.33, variation),
            Self::Hit => (Hit, 0.88, variation),
            Self::Hurt => (Hurt, 0.88, variation),
            Self::Eat => (Eat, 0.50, variation),
            Self::Pickup => (Pickup, 0.31, 1.0),
            Self::Craft => (Craft, 0.50, 1.0),
            Self::Open => (Open, 0.30, 1.0),
            Self::Close => (Close, 0.25, 1.0),
            Self::Select => (Select, 0.17, 1.0),
            Self::Travel => (Travel, 0.55, 1.0),
            Self::Thunder(gain) => (Thunder, gain, variation),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Source;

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
    fn variants_follow_their_material() {
        assert_eq!(material(BIRCH_LOG).tap, TapWood);
        assert_eq!(material(STAINED_GLASS_FIRST).broken, BreakGlass);
        assert_eq!(material(SNOW_LAYER).step, StepSand);
        assert_eq!(material(SAVANNA_GRASS).step, StepGrass);
        assert_eq!(material(DIRT).step, StepSoil);
        assert_eq!(material(COBBLE).step, StepStone);
    }
}
