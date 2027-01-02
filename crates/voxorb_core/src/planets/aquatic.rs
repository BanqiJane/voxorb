//! Ocean relief and water classification for sediments, plants and animals.
use super::{
    block, hash2, seabed_gravel_at, smooth01, ClimateZone, ColumnSample, NoisePoint, PlanetTerrain,
    PlanetType, TerrainProfile, WaterOrigin,
};
use crate::terrain_common::CHUNK_USIZE;

pub const DEEP_OCEAN_DEPTH: i32 = 64;

pub(super) fn trench_at(p: NoisePoint, seed: i32) -> f64 {
    let fault = p.divide(2350.0).fbm(seed ^ 0x4fc7, 3);
    smooth01(1.0 - (fault - 0.48).abs() / 0.045)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterBody {
    Fresh,
    Marine,
}

/// Visual blend only. Keep the two weights compact enough to cache every
/// column, including dry land where a player might later place water.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaterColor {
    climate: ClimateZone,
    river: u8,
    swamp: u8,
}

impl WaterColor {
    pub const OCEAN: Self = Self::sea(ClimateZone::Temperate);
    pub const RIVER: Self = Self {
        river: 255,
        ..Self::OCEAN
    };

    pub(super) const fn sea(climate: ClimateZone) -> Self {
        Self {
            climate,
            river: 0,
            swamp: 0,
        }
    }

    pub(super) fn life(
        climate: ClimateZone,
        inland: f64,
        moisture: f64,
        variant: f64,
        elevation: i32,
    ) -> Self {
        // Follow the same continuous fields as the biome generator. Extend
        // the wetland into nearby shallows even when the bed turns to sand.
        let river = smooth01(0.5 + inland / 0.04);
        let wetland = match climate {
            ClimateZone::Tropical => smooth01((0.48 - variant) / 0.08),
            ClimateZone::Temperate => smooth01((0.45 - variant) / 0.08),
            ClimateZone::Frigid => 0.0,
        };
        let shallow =
            smooth01(f64::from(elevation + 7) / 4.0) * smooth01(f64::from(11 - elevation) / 4.0);
        let swamp = wetland * smooth01((moisture - 0.58) / 0.08) * shallow;
        Self {
            climate,
            river: (river * 255.0).round() as u8,
            swamp: (swamp * 255.0).round() as u8,
        }
    }

    /// The Web palette in display RGB, before depth and lighting.
    pub fn rgb(self) -> [f32; 3] {
        let sea = match self.climate {
            ClimateZone::Tropical => [0.20, 0.54, 0.86],
            ClimateZone::Temperate => [0.25, 0.48, 0.88],
            ClimateZone::Frigid => [0.21, 0.40, 0.78],
        };
        let river = [0.20, 0.76, 0.56];
        let swamp = if self.climate == ClimateZone::Tropical {
            [0.28, 0.53, 0.41]
        } else {
            [0.43, 0.51, 0.37]
        };
        std::array::from_fn(|i| {
            let base = sea[i] + (river[i] - sea[i]) * (self.river as f32 / 255.0);
            base + (swamp[i] - base) * self.swamp_weight()
        })
    }

    pub(crate) fn swamp_weight(self) -> f32 {
        self.swamp as f32 / 255.0
    }

    pub(crate) fn fresh_weight(self) -> f32 {
        let river = self.river as f32 / 255.0;
        river + (1.0 - river) * self.swamp_weight()
    }
}

impl ColumnSample {
    pub fn is_swamp_pool(&self) -> bool {
        self.under_water_depth == 1 && matches!(self.biome_name, "热带沼泽" | "温带沼泽")
    }

    pub fn water_body(&self) -> Option<WaterBody> {
        if self.under_water_depth <= 0 {
            return None;
        }
        match self.biome_name {
            _ if self.is_swamp_pool() => Some(WaterBody::Fresh),
            "岩石河床" | "砾石河床" | "泥质河床" | "沙质河床" | "冰封河道" | "冰封湖泊"
            | "山涧" | "瀑布深潭" => Some(WaterBody::Fresh),
            "热带海洋" | "温带海洋" | "冰封海洋" | "深海海盆" | "砾石海床" | "浅海" => {
                Some(WaterBody::Marine)
            }
            _ => None,
        }
    }

    /// Inclusive bounds of the actual liquid, excluding any ice cap.
    pub fn water_bounds(&self) -> (i32, i32) {
        let top = if self.has_ice_cap {
            self.height - self.cover_depth
        } else {
            self.height + self.under_water_depth
        };
        (top - self.under_water_depth + 1, top)
    }

    /// Distance below the water surface, measured from the underside of any ice.
    pub fn dive_depth(&self, eye_y: f32) -> f32 {
        let top = self.water_bounds().1 as f32;
        let surface = top + crate::water::fluid_top_height(block::WATER, 0, self.has_ice_cap);
        (surface - eye_y).clamp(0., self.under_water_depth as f32)
    }
}

impl PlanetTerrain {
    pub(super) fn deepen_ocean(&self, x: i32, z: i32, profile: &mut TerrainProfile) {
        let sea = self.config.sea_level as f64;
        let depth = sea - profile.height;
        let (slope, drop) = match self.config.planet_type {
            // The continental field already contains ridges and trenches. Keep
            // the inner shelf and lower the plains from about 47 to 72 blocks.
            PlanetType::Life
                if depth > 13.0
                    && profile.continent < 0.43
                    && profile.water_origin(sea) == WaterOrigin::Ocean =>
            {
                (smooth01((depth - 13.0) / 22.0), 25.0)
            }
            // Island chains have much narrower shelves and originally lacked
            // subduction trenches. Follow the same long faults as life worlds.
            PlanetType::Ocean if depth > 10.0 => (
                smooth01((depth - 10.0) / 14.0),
                54.0 + 30.0 * self.sample_field(x, z, trench_at),
            ),
            _ => return,
        };
        let relief = self.sample_field(x, z, |p, s| p.divide(55.0).fbm(s ^ 0x632f, 3));
        let depth = depth + slope * (drop + (relief - 0.5) * 12.0);
        // Compress only the bottoms of trenches. Even the deepest retain at
        // least 14 blocks for sediment, a rock roof, caves and bedrock.
        let bed = sea - depth;
        profile.height = if bed < 34.0 {
            14.0 + 20.0 * ((bed - 34.0) / 20.0).exp()
        } else {
            bed
        };
    }

    pub(super) fn aquatic_column(&self, data: &mut [u8], x: i32, z: i32, col: &ColumnSample) {
        if !self.has_aquatic_life {
            return;
        }
        let Some(body) = col.water_body() else { return };
        let (base, top) = col.water_bounds();
        let at = |y: i32| y as usize * CHUNK_USIZE * CHUNK_USIZE;
        let depth = col.under_water_depth;
        let fresh = body == WaterBody::Fresh;
        if col.has_ice_cap && base > 2 {
            let coarse = self.sample_field(x, z, seabed_gravel_at) > 0.48;
            data[at(base - 1)] = match (fresh, coarse) {
                (true, true) => block::CLAY,
                (true, false) => block::SILT,
                (false, true) => block::GRAVEL,
                (false, false) => block::SAND,
            };
        }

        if depth > 48 || matches!(col.biome_name, "山涧" | "瀑布深潭") {
            return;
        }
        // Canonical coordinates keep patches continuous across chunk borders and poles.
        let patch = self.sample_field(x, z, |p, seed| p.scale(0.113).fbm(seed ^ 0x6852, 2));
        let roll = hash2(x, z, self.seed ^ 0x24df);
        let variation = hash2(x, z, self.seed ^ 0xb691);
        if col.is_swamp_pool() {
            // One waterlogged rhizome supports either a pad or a flowering pad.
            let density = self.config.richness.plant_density() + (patch - 0.35).max(0.) * 0.85;
            if roll < density {
                data[at(base)] = block::LOTUS_ROOT;
                data[at(top + 1)] = if variation < 0.30 {
                    block::LOTUS_FLOWER
                } else {
                    block::LOTUS_LEAF
                };
            }
            return;
        }
        let cold = col.climate == ClimateZone::Frigid;
        if fresh && !cold && depth <= 9 && patch > 0.55 && variation < 0.28 {
            data[at(top + 1)] = block::WATER_HYACINTH;
        }
        let light = if cold { 0.32 } else { 1.0 };
        let density = (0.07 + (patch - 0.34).max(0.0) * 0.82) * light;
        let reef = match col.climate {
            ClimateZone::Tropical => patch < 0.45,
            ClimateZone::Temperate => patch < 0.22,
            ClimateZone::Frigid => false,
        };
        if !fresh && reef && depth <= 36 && roll < 0.38 {
            data[at(base)] = if variation < 0.55 && col.climate == ClimateZone::Tropical {
                block::CORAL
            } else {
                block::FAN_CORAL
            };
        } else if !fresh && depth >= 4 && patch > 0.53 && roll < density * 0.58 {
            let height = (3 + (variation * 10.) as i32).min(depth - 1);
            for y in base..base + height {
                data[at(y)] = block::KELP;
            }
        } else if (fresh || depth <= 32) && roll < density {
            data[at(base)] = block::WATER_GRASS;
            if base < top && data[at(base + 1)] == block::WATER && self.double_grass_at(x, z) {
                data[at(base + 1)] = block::WATER_GRASS;
            }
        }
    }
}
