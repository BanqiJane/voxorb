//! 6 procedural planet types, atmosphere tiers, 3D caves, 3-pipe interconnected tunnels,
//! tunnel-wall ore concentration, waterfalls, and biomes.

mod aquatic;
pub use aquatic::{WaterBody, WaterColor, DEEP_OCEAN_DEPTH};
mod continents;
use continents::Continents;
mod entrances;
mod flower_fields;
use flower_fields::FlowerField;
mod surface_noise;
use surface_noise::NoisePoint;
mod trees;
pub use trees::DistantTree;
mod underground;
mod waterfalls;

use crate::block_ids::block;
use crate::noise::{hash2, hash3, lerp, smooth};
use crate::surface_topology::surface_block;
use crate::terrain_common::{CHUNK, CHUNK_VOLUME, DEPTH, HEIGHT};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

pub const DEEPSLATE_TOP: i32 = 28 + DEPTH; // 88
/// Base lava table measured from bedrock. Isolated cave pools can form above it.
pub const LAVA_LEVEL: i32 = 10;
pub const FROZEN_SEA_HEIGHT: i32 = 46 + DEPTH; // 106
pub const HOME_X: i32 = 8;
pub const HOME_Z: i32 = 8;
pub const TUNNEL_WALL: f64 = 1.9;
pub const TUNNEL_MIN_Y: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanetType {
    Life,
    Mineral,
    Ocean,
    Desert,
    Ice,
    Scorched,
}

impl PlanetType {
    pub fn label(self) -> &'static str {
        match self {
            PlanetType::Life => "生命星球",
            PlanetType::Mineral => "矿藏星球",
            PlanetType::Ocean => "海洋星球",
            PlanetType::Desert => "沙漠星球",
            PlanetType::Ice => "冰封星球",
            PlanetType::Scorched => "炙热星球",
        }
    }

    pub fn is_mine_type(self) -> bool {
        matches!(
            self,
            PlanetType::Desert | PlanetType::Ice | PlanetType::Ocean
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Richness {
    Sparse,
    Normal,
    Lush,
}

impl Richness {
    pub fn label(self) -> &'static str {
        match self {
            Richness::Sparse => "稀疏",
            Richness::Normal => "普通",
            Richness::Lush => "旺盛",
        }
    }

    pub fn tree_density(self) -> f64 {
        match self {
            Richness::Sparse => 0.012,
            Richness::Normal => 0.037,
            Richness::Lush => 0.070,
        }
    }

    pub fn plant_density(self) -> f64 {
        match self {
            Richness::Sparse => 0.065,
            Richness::Normal => 0.16,
            Richness::Lush => 0.32,
        }
    }

    pub fn fauna_density(self) -> f64 {
        match self {
            Richness::Sparse => 0.35,
            Richness::Normal => 1.0,
            Richness::Lush => 1.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AtmosphereTier {
    None,
    Thin,
    Variable,
    Thick,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AtmosphereConfig {
    pub tier: AtmosphereTier,
    pub has_atmosphere: bool,
    pub has_clouds: bool,
    pub thickness: f64,
    pub density: f64,
    pub scale_height: f64,
    pub sky_color: [u8; 3],
    pub air_color: [u8; 3],
    pub cloud_cover: f64,
}

impl AtmosphereConfig {
    pub fn strength(&self) -> f64 {
        ((self.density.max(0.0) / 1.2).sqrt()).min(1.0)
    }

    pub fn outer_altitude(&self, base: f64) -> f64 {
        base * (if self.thickness > 0.0 {
            self.thickness
        } else {
            1.0
        })
        .clamp(0.55, 1.6)
    }

    pub fn label(&self) -> &'static str {
        match self.tier {
            AtmosphereTier::None => "真空",
            AtmosphereTier::Thin => "稀薄大气",
            AtmosphereTier::Variable => {
                if self.density > 0.8 {
                    "厚实大气"
                } else {
                    "中等大气"
                }
            }
            AtmosphereTier::Thick => "浓厚大气",
        }
    }
}

/// Saves from before versioning used the original web generator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Generation {
    #[default]
    Legacy,
    Continents,
    SphericalPoles,
    DeepOceans,
}

impl Generation {
    pub const CURRENT: Self = Self::DeepOceans;

    pub fn has_continents(self) -> bool {
        self != Self::Legacy
    }

    fn has_spherical_poles(self) -> bool {
        matches!(self, Self::SphericalPoles | Self::DeepOceans)
    }

    pub fn has_deep_oceans(self) -> bool {
        self == Self::DeepOceans
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PlanetConfig {
    #[serde(default)]
    pub generation: Generation,
    pub planet_type: PlanetType,
    pub richness: Richness,
    pub sea_level: i32,
    pub atmosphere: AtmosphereConfig,
    pub fauna_density: f64,
    /// Set from the body's habitable-zone membership by the galaxy generator.
    pub allow_life: bool,
}

pub fn create_planet(
    planet_type: PlanetType,
    richness: Richness,
    atmosphere_roll: Option<f64>,
) -> PlanetConfig {
    let sea_level = match planet_type {
        PlanetType::Life => 44 + DEPTH,
        PlanetType::Ocean => 58 + DEPTH,
        PlanetType::Scorched => 52 + DEPTH,
        PlanetType::Mineral | PlanetType::Desert | PlanetType::Ice => -1 + DEPTH,
    };

    let mut atmo = match planet_type {
        PlanetType::Life => AtmosphereConfig {
            tier: AtmosphereTier::Thick,
            has_atmosphere: true,
            has_clouds: true,
            thickness: 1.0,
            density: 1.55,
            scale_height: 42.0,
            sky_color: [0x87, 0xce, 0xeb],
            air_color: [0x78, 0xc8, 0xee],
            cloud_cover: 0.8,
        },
        PlanetType::Ocean => AtmosphereConfig {
            tier: AtmosphereTier::Thick,
            has_atmosphere: true,
            has_clouds: true,
            thickness: 1.0,
            density: 1.7,
            scale_height: 46.0,
            sky_color: [0x87, 0xce, 0xeb],
            air_color: [0x7d, 0xcb, 0xff],
            cloud_cover: 0.6,
        },
        PlanetType::Ice => AtmosphereConfig {
            tier: AtmosphereTier::Thick,
            has_atmosphere: true,
            has_clouds: true,
            thickness: 0.9,
            density: 0.95,
            scale_height: 34.0,
            sky_color: [0xaa, 0xcb, 0xea],
            air_color: [0xb5, 0xdf, 0xf5],
            cloud_cover: 0.33,
        },
        PlanetType::Scorched => AtmosphereConfig {
            tier: AtmosphereTier::None,
            has_atmosphere: false,
            has_clouds: false,
            thickness: 0.0,
            density: 0.0,
            scale_height: 0.0,
            sky_color: [0x1b, 0x0a, 0x07],
            air_color: [0, 0, 0],
            cloud_cover: 0.0,
        },
        PlanetType::Mineral | PlanetType::Desert => AtmosphereConfig {
            tier: AtmosphereTier::None,
            has_atmosphere: false,
            has_clouds: false,
            thickness: 0.0,
            density: 0.0,
            scale_height: 0.0,
            sky_color: [0x02, 0x05, 0x0d],
            air_color: [0, 0, 0],
            cloud_cover: 0.0,
        },
    };

    if matches!(
        planet_type,
        PlanetType::Desert | PlanetType::Ice | PlanetType::Scorched
    ) {
        if let Some(roll) = atmosphere_roll {
            if roll.is_finite() {
                let (sky_col, air_col) = match planet_type {
                    PlanetType::Desert => ([0xc9, 0xa3, 0x75], [0xe4, 0xb5, 0x82]),
                    PlanetType::Ice => ([0xaa, 0xcb, 0xea], [0xb5, 0xdf, 0xf5]),
                    _ => ([0x4a, 0x1a, 0x11], [0xff, 0x8a, 0x4d]),
                };
                if roll < 0.60 {
                    atmo = AtmosphereConfig {
                        tier: AtmosphereTier::None,
                        has_atmosphere: false,
                        has_clouds: false,
                        thickness: 0.0,
                        density: 0.0,
                        scale_height: 0.0,
                        sky_color: if planet_type == PlanetType::Scorched {
                            [0x1b, 0x0a, 0x07]
                        } else {
                            [0x02, 0x05, 0x0d]
                        },
                        air_color: [0, 0, 0],
                        cloud_cover: 0.0,
                    };
                } else {
                    let seed_key = (roll * 4294967296.0).floor() as i64 as i32;
                    let n = |ch: i32| hash2(seed_key, ch, 0x3c6e_f372);
                    if roll < 0.88 {
                        atmo = AtmosphereConfig {
                            tier: AtmosphereTier::Thin,
                            has_atmosphere: true,
                            has_clouds: true,
                            thickness: 0.62 + 0.12 * n(1),
                            density: 0.18 + 0.10 * n(2),
                            scale_height: 18.0 + 10.0 * n(3),
                            sky_color: sky_col,
                            air_color: air_col,
                            cloud_cover: 0.05 + 0.06 * n(4),
                        };
                    } else {
                        atmo = AtmosphereConfig {
                            tier: AtmosphereTier::Variable,
                            has_atmosphere: true,
                            has_clouds: true,
                            thickness: 0.78 + 0.72 * n(1),
                            density: 0.24 + 1.00 * n(2),
                            scale_height: 22.0 + 28.0 * n(3),
                            sky_color: sky_col,
                            air_color: air_col,
                            cloud_cover: 0.10 + 0.50 * n(4),
                        };
                    }
                }
            }
        }
    }

    PlanetConfig {
        generation: Generation::CURRENT,
        planet_type,
        richness,
        sea_level,
        atmosphere: atmo,
        fauna_density: if planet_type == PlanetType::Life {
            richness.fauna_density()
        } else {
            0.0
        },
        allow_life: planet_type == PlanetType::Life,
    }
}

#[derive(Debug, Clone, Copy)]
struct TunnelPipe {
    scale: f64,
    y_scale: f64,
    band: f64,
    ax: f64,
    ay: f64,
    az: f64,
    a_salt: i32,
    bx: f64,
    by: f64,
    bz: f64,
    b_salt: i32,
}

const TUNNEL_SETS: [TunnelPipe; 3] = [
    // Narrow branches, winding passages, then longer galleries. The last pair
    // changes more slowly in all three axes, leaving headroom on steep slopes.
    TunnelPipe {
        scale: 0.045,
        y_scale: 0.075,
        band: 0.036,
        ax: 11.0,
        ay: -7.0,
        az: 23.0,
        a_salt: 0x2c4a,
        bx: -31.0,
        by: 17.0,
        bz: -13.0,
        b_salt: 0x9f13,
    },
    TunnelPipe {
        scale: 0.045,
        y_scale: 0.075,
        band: 0.041,
        ax: -73.0,
        ay: 29.0,
        az: 61.0,
        a_salt: 0x4b8e,
        bx: 47.0,
        by: -43.0,
        bz: -89.0,
        b_salt: 0xd61f,
    },
    TunnelPipe {
        scale: 0.022,
        y_scale: 0.038,
        band: 0.046,
        ax: -57.0,
        ay: 41.0,
        az: 77.0,
        a_salt: 0x51d3,
        bx: 93.0,
        by: -19.0,
        bz: -47.0,
        b_salt: 0x7ac1,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClimateZone {
    Tropical,
    Temperate,
    Frigid,
}

#[derive(Debug, Clone, Copy)]
pub struct RegionGroup {
    pub group: &'static str,
    pub labels: &'static [&'static str],
}

pub fn regions_for_planet_type(ptype: PlanetType) -> &'static [RegionGroup] {
    match ptype {
        PlanetType::Life => &[
            RegionGroup {
                group: "热带",
                labels: &[
                    "热带雨林",
                    "热带季雨林",
                    "热带草原",
                    "热带沼泽",
                    "热带沙漠",
                    "热带红漠",
                    "热带海洋",
                ],
            },
            RegionGroup {
                group: "温带",
                labels: &[
                    "温带阔叶林",
                    "黑森林",
                    "白桦林",
                    "杨树林",
                    "温带草原",
                    "花海",
                    "温带荒原",
                    "温带沼泽",
                    "温带海洋",
                ],
            },
            RegionGroup {
                group: "寒带",
                labels: &[
                    "针叶林",
                    "寒带草原",
                    "寒带苔原",
                    "冻土层",
                    "雪原",
                    "冰封海洋",
                ],
            },
            RegionGroup {
                group: "山地与水域",
                labels: &[
                    "雪岭",
                    "岩岭",
                    "砾石山顶",
                    "山涧",
                    "瀑布崖",
                    "瀑布深潭",
                    "泥质河床",
                    "沙质河床",
                    "砾石河床",
                    "岩石河床",
                    "冰封河道",
                    "沙岸",
                    "泥岸",
                    "乱石岸",
                ],
            },
        ],
        PlanetType::Mineral => &[RegionGroup {
            group: "矿藏星球",
            labels: &["砾石荒原", "断崖台地", "岩石平原", "岩石山"],
        }],
        PlanetType::Ocean => &[RegionGroup {
            group: "海洋星球",
            labels: &["岩石岛", "沙岸", "浅海", "深海海盆", "砾石海床"],
        }],
        PlanetType::Desert => &[RegionGroup {
            group: "沙漠星球",
            labels: &["沙丘", "沙丘谷地"],
        }],
        PlanetType::Ice => &[RegionGroup {
            group: "冰封星球",
            labels: &["雪原", "雪岭", "冰川", "冰封海洋", "冰封河道"],
        }],
        PlanetType::Scorched => &[RegionGroup {
            group: "炙热星球",
            labels: &[
                "黑石平原",
                "玄武岩原",
                "玄武岩岭",
                "花岗岩平原",
                "花岗岩山",
                "砾石原",
                "岩浆原",
                "岩浆海岸",
                "熔岩海床",
            ],
        }],
    }
}

/// Latitude band `[lat_min, lat_max]` (0 = equator, 1 = pole) for targeted global biome search on Life planets.
pub fn life_region_band(region: &str) -> Option<(f64, f64)> {
    match region {
        "热带雨林" | "热带季雨林" | "热带草原" | "热带沼泽" | "热带沙漠" | "热带红漠"
        | "热带海洋" => Some((0.0, 0.34)),
        "温带阔叶林" | "黑森林" | "白桦林" | "杨树林" | "温带草原" | "温带荒原" | "温带沼泽"
        | "温带海洋" | "花海" => Some((0.28, 0.70)),
        "针叶林" | "寒带草原" | "寒带苔原" | "冻土层" => Some((0.66, 0.96)),
        "雪原" => Some((0.84, 1.0)),
        "冰封海洋" | "冰封河道" => Some((0.65, 1.0)),
        "雪岭" => Some((0.30, 1.0)),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ColumnSample {
    pub height: i32,
    pub biome_name: &'static str,
    pub surface_block: u8,
    pub sub_block: u8,
    pub cover_depth: i32,
    pub climate: ClimateZone,
    pub moisture: f64,
    pub has_ice_cap: bool,
    pub ice_depth: i32,
    pub water_color: WaterColor,
    pub under_water_depth: i32,
    pub snow_layers: u8,
}

impl ColumnSample {
    /// Ice covers buried water. Springs, waterfalls and swamp pools can
    /// have exposed water above sea level.
    pub fn fluid_level(&self, sea: i32) -> i32 {
        if self.has_ice_cap || self.under_water_depth == 0 {
            sea
        } else {
            sea.max(self.height + self.under_water_depth)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaterOrigin {
    Ocean,
    Lake,
    River,
}

impl WaterOrigin {
    fn frozen_name(self) -> &'static str {
        match self {
            Self::Ocean => "冰封海洋",
            Self::Lake => "冰封湖泊",
            Self::River => "冰封河道",
        }
    }
}

struct TerrainProfile {
    height: f64,
    continent: f64,
    // Keep the amount removed by each operation so that longitude blending
    // preserves which one actually took the ground below sea level.
    lake_cut: f64,
    river_cut: f64,
}

struct FrozenWater {
    bed: i32,
    origin: WaterOrigin,
}

impl TerrainProfile {
    fn water_origin(&self, sea: f64) -> WaterOrigin {
        let before_river = self.height + self.river_cut;
        if self.height < sea && before_river >= sea {
            WaterOrigin::River
        } else if before_river < sea && before_river + self.lake_cut >= sea {
            WaterOrigin::Lake
        } else {
            WaterOrigin::Ocean
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WaterfallSite {
    pub x: i32,
    pub z: i32,
    pub top_y: i32,
    pub pool_y: i32,
    pub dx: f64,
    pub dz: f64,
    pub radius: i32,
}

#[inline]
fn smooth01(v: f64) -> f64 {
    smooth(v.clamp(0.0, 1.0))
}

#[inline]
fn frozen_relief_at(p: NoisePoint, seed: i32) -> f64 {
    let basin = p.scale(0.004).offset(59.0, -93.0).fbm(seed ^ 0x4c2f, 4);
    let ridge = 1.0
        - (2.0
            * p.stretch(0.014, 0.011)
                .offset(-71.0, 45.0)
                .fbm(seed ^ 0x86d3, 3)
            - 1.0)
            .abs();
    let drift = p.scale(0.032).offset(26.0, 57.0).fbm(seed ^ 0x73e5, 2) - 0.5;
    (basin - 0.48) * 62.0 + drift * 10.0 + ridge.powi(3) * (basin - 0.34).max(0.0) * 115.0
}

#[inline]
fn frozen_river_offset_at(p: NoisePoint, seed: i32) -> f64 {
    p.stretch(0.011, 0.008)
        .offset(95.0, -67.0)
        .fbm(seed ^ 0x1ede, 2)
        - 0.5
}

#[inline]
fn snow_line_offset_at(p: NoisePoint, seed: i32) -> f64 {
    (p.scale(0.021).offset(-63.0, 41.0).fbm(seed ^ 0x3b91, 2) - 0.5) * 8.0
}

#[inline]
fn life_warp(p: NoisePoint, seed: i32) -> NoisePoint {
    let warp_x = (p.scale(0.003).offset(17.0, -31.0).fbm(seed ^ 0x3b71, 2) - 0.5) * 56.0;
    let warp_z = (p.scale(0.003).offset(-43.0, 23.0).fbm(seed ^ 0x6d93, 2) - 0.5) * 56.0;
    p.offset(warp_x, warp_z)
}

#[inline]
fn shore_patch_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.038).offset(83.0, -49.0).fbm(seed ^ 0x47c3, 2)
}

#[inline]
fn shore_rock_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.056).offset(-27.0, 91.0).fbm(seed ^ 0xa31f, 2)
}

#[inline]
fn seabed_gravel_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.045).offset(-37.0, 83.0).fbm(seed ^ 0x3c7f, 2)
}

#[inline]
fn mountain_gravel_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.037).offset(71.0, -43.0).fbm(seed ^ 0x6a1d, 3)
}

#[inline]
fn mineral_rock_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.004).offset(31.0, 17.0).fbm(seed ^ 0x8e4b, 3)
}

#[inline]
fn scorched_rock_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.0032).offset(29.0, -73.0).fbm(seed ^ 0x7c4f, 2)
}

#[inline]
fn scorched_patch_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.009).offset(-47.0, 61.0).fbm(seed ^ 0x2d9b, 2)
}

#[inline]
fn scorched_vent_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.015).offset(83.0, -31.0).fbm(seed ^ 0x9e27, 2)
}

#[inline]
fn climate_edge_noise_at(p: NoisePoint, seed: i32) -> f64 {
    p.scale(0.0020).offset(-37.0, 71.0).fbm(seed ^ 0x5d1b, 2) - 0.5
}

#[inline]
fn life_biome_warp_at(p: NoisePoint, seed: i32) -> NoisePoint {
    let wx = (p.scale(0.0020).offset(41.0, -67.0).fbm(seed ^ 0x4a7d, 2) - 0.5) * 180.0;
    let wz = (p.scale(0.0020).offset(-59.0, 29.0).fbm(seed ^ 0x91c3, 2) - 0.5) * 180.0;
    p.offset(wx, wz)
}

#[inline]
fn stretch_biome_noise(value: f64) -> f64 {
    smooth01((value - 0.17) / 0.66)
}

#[inline]
fn life_moisture_at(p: NoisePoint, seed: i32) -> f64 {
    let warped = life_biome_warp_at(p, seed);
    stretch_biome_noise(
        warped
            .scale(0.00145)
            .offset(113.0, -145.0)
            .fbm(seed ^ 0xbd27, 2),
    )
}

#[inline]
fn life_variant_at(p: NoisePoint, seed: i32) -> f64 {
    let warped = life_biome_warp_at(p, seed ^ 0x1357);
    stretch_biome_noise(
        warped
            .scale(0.00165)
            .offset(-83.0, 47.0)
            .fbm(seed ^ 0x2e6f, 2),
    )
}

// Each lattice point hosts a small, offset pool. Its reach including jitter
// and shoreline noise stays below the spacing, so four candidates suffice.
fn swamp_pool_at(p: NoisePoint, seed: i32) -> f64 {
    let (x, z) = (p.x, p.z);
    const SPACING: f64 = 8.0;
    let gx = (x / SPACING).floor() as i32;
    let gz = (z / SPACING).floor() as i32;
    let mut edge = f64::NEG_INFINITY;
    for iz in gz..=gz + 1 {
        for ix in gx..=gx + 1 {
            let cx = ix as f64 * SPACING + (hash2(ix, iz, seed ^ 0x62db) - 0.5) * 6.0;
            let cz = iz as f64 * SPACING + (hash2(ix, iz, seed ^ 0xab15) - 0.5) * 6.0;
            let radius = 2.0 + hash2(ix, iz, seed ^ 0x376d) * 1.8;
            edge = edge.max(radius - ((x - cx).powi(2) + (z - cz).powi(2)).sqrt());
        }
    }
    edge + (p.scale(0.32).fbm(seed ^ 0xd73a, 2) - 0.5) * 2.2
}

#[inline]
fn polar_undulation_at(p: NoisePoint, seed: i32) -> f64 {
    let swell = p.scale(0.009).offset(-47.0, 63.0).fbm(seed ^ 0x72c5, 3) - 0.5;
    let drift = p.scale(0.026).offset(19.0, -37.0).fbm(seed ^ 0x3a8d, 2) - 0.5;
    swell * 12.5 + drift * 4.2
}

#[derive(Debug, Clone)]
pub struct PlanetTerrain {
    pub seed: i32,
    pub config: PlanetConfig,
    pub surface_size: Option<i32>,
    continents: Option<Continents>,
    half_size: i32,
    seam_width: f64,
    polar_climate_width: i32,
    polar_height: [i32; 2],
    wind_x: f64,
    wind_z: f64,
    pub desert_has_life: bool,
    pub has_aquatic_life: bool,
    pub waterfalls: Vec<WaterfallSite>,
    entrances: entrances::EntranceCache,
    pub(crate) flower_fields: Vec<FlowerField>,
    pub(crate) forest: trees::ForestProgress,
}

impl PlanetTerrain {
    pub fn new(seed: i32, config: PlanetConfig, surface_size: Option<i32>) -> Self {
        let wind_angle = hash2(21, 9, seed) * TAU;
        let desert_has_life = config.allow_life && hash2(17, -11, seed ^ 0x56ac) < 0.02;
        // One stable roll per body, shared by seafloor growth and wild spawns.
        let has_aquatic_life = match config.planet_type {
            PlanetType::Life => true,
            PlanetType::Ocean => {
                let chance = if config.allow_life { 0.30 } else { 0.000_004 };
                hash2(31, -17, seed ^ 0x6f63_6561) < chance
            }
            _ => false,
        };
        let half_size = surface_size.map(|s| s / 2).unwrap_or(i32::MAX / 2);
        let seam_width = surface_size
            .map(|s| (s as f64 / 8.0).min(64.0))
            .unwrap_or(0.0);
        let polar_climate_width = surface_size
            .map(|s| {
                if config.generation.has_spherical_poles() {
                    (s / 9).max(1) // last 20 degrees
                } else {
                    (s / 6).clamp(4, 224)
                }
            })
            .unwrap_or(0);
        let mut t = Self {
            seed,
            config,
            surface_size,
            continents: (config.planet_type == PlanetType::Life
                && config.generation.has_continents())
            .then(|| Continents::new(seed, surface_size)),
            half_size,
            seam_width,
            polar_climate_width,
            polar_height: [48 + DEPTH, 48 + DEPTH],
            wind_x: wind_angle.cos() * 0.032,
            wind_z: wind_angle.sin() * 0.032,
            desert_has_life,
            has_aquatic_life,
            waterfalls: Vec::new(),
            entrances: Default::default(),
            flower_fields: Vec::new(),
            forest: Default::default(),
        };
        if !config.generation.has_spherical_poles() {
            t.polar_height = t.compute_polar_heights();
        }
        if config.planet_type == PlanetType::Life {
            t.init_waterfalls();
            t.init_flower_fields();
        }
        t
    }

    #[inline]
    fn outside_chart(&self, x: i32, z: i32) -> bool {
        self.surface_size.is_some()
            && (x < -self.half_size
                || x >= self.half_size
                || z < -self.half_size
                || z >= self.half_size)
    }

    #[inline]
    fn canonical_xz(&self, x: i32, z: i32) -> (i32, i32) {
        if let Some(sz) = self.surface_size {
            if self.outside_chart(x, z) {
                let sb = surface_block(x, z, sz);
                return (sb.x, sb.z);
            }
        }
        (x, z)
    }

    #[inline]
    fn longitude_blend(&self, x: i32) -> f64 {
        if self.seam_width <= 1.0 {
            return 0.0;
        }
        let start = self.half_size as f64 - self.seam_width;
        if (x as f64) < start {
            return 0.0;
        }
        smooth01((x as f64 - start) / (self.seam_width - 1.0))
    }

    fn compute_polar_heights(&self) -> [i32; 2] {
        let base_polar = match self.config.planet_type {
            PlanetType::Life => 48 + DEPTH,
            PlanetType::Mineral => 68 + DEPTH,
            PlanetType::Ocean => 36 + DEPTH,
            PlanetType::Desert => 52 + DEPTH,
            PlanetType::Ice => 78 + DEPTH,
            PlanetType::Scorched => 58 + DEPTH,
        };
        let Some(sz) = self.surface_size else {
            return [
                base_polar + (hash2(-1, 47, self.seed) * 4.0).floor() as i32,
                base_polar + (hash2(1, 47, self.seed) * 4.0).floor() as i32,
            ];
        };
        if self.polar_climate_width <= 0 {
            return [
                base_polar + (hash2(-1, 47, self.seed) * 4.0).floor() as i32,
                base_polar + (hash2(1, 47, self.seed) * 4.0).floor() as i32,
            ];
        }
        let sample_dist = ((self.polar_climate_width as f64 * 0.45).floor() as i32).clamp(1, 96);
        let count = sz.clamp(1, 32);
        let sea = self.config.sea_level as f64;
        let trimmed_mean = |sorted: &[f64]| -> f64 {
            let lo = (sorted.len() as f64 * 0.25).floor() as usize;
            let hi = ((sorted.len() as f64 * 0.75).ceil() as usize)
                .max(lo + 1)
                .min(sorted.len());
            let sum: f64 = sorted[lo..hi].iter().sum();
            sum / (hi - lo) as f64
        };

        let mut out = [base_polar; 2];
        for (idx, &pole) in [-1i32, 1i32].iter().enumerate() {
            let z = if pole < 0 {
                -self.half_size + sample_dist
            } else {
                self.half_size - 1 - sample_dist
            };
            let mut samples = Vec::with_capacity(count as usize);
            for i in 0..count {
                let x = -self.half_size
                    + (((i as f64 + 0.5) * sz as f64 / count as f64).floor() as i32);
                samples.push(self.profile_at(x, z).height);
            }
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let median = samples[samples.len() / 2];
            let regional = trimmed_mean(&samples);
            out[idx] = match self.config.planet_type {
                PlanetType::Life => {
                    let target = lerp(sea + 4.0, regional, 0.35);
                    target.clamp(sea + 3.0, sea + 10.0).round() as i32
                }
                PlanetType::Ice => {
                    if median <= FROZEN_SEA_HEIGHT as f64 + 1.5 {
                        FROZEN_SEA_HEIGHT
                    } else {
                        regional
                            .clamp(FROZEN_SEA_HEIGHT as f64 + 2.0, (58 + DEPTH) as f64)
                            .round() as i32
                    }
                }
                PlanetType::Ocean => {
                    let mut beds: Vec<f64> = samples.iter().map(|&h| h.min(sea - 10.0)).collect();
                    beds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    trimmed_mean(&beds)
                        .clamp((24 + DEPTH) as f64, sea - 14.0)
                        .round() as i32
                }
                PlanetType::Scorched => {
                    if median < sea {
                        let mut beds: Vec<f64> =
                            samples.iter().map(|&h| h.min(sea - 3.0)).collect();
                        beds.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                        trimmed_mean(&beds)
                            .clamp((26 + DEPTH) as f64, sea - 5.0)
                            .round() as i32
                    } else {
                        regional.clamp(sea + 5.0, (68 + DEPTH) as f64).round() as i32
                    }
                }
                PlanetType::Mineral => regional
                    .clamp((40 + DEPTH) as f64, (67 + DEPTH) as f64)
                    .round() as i32,
                PlanetType::Desert => regional
                    .clamp((38 + DEPTH) as f64, (56 + DEPTH) as f64)
                    .round() as i32,
            };
        }
        out
    }

    fn polar_progress_at(&self, x: i32, z: i32) -> f64 {
        if self.polar_climate_width <= 0 {
            return 1.0;
        }
        let (x, z) = self.canonical_xz(x, z);
        let distance = (z + self.half_size).min(self.half_size - 1 - z);
        if distance >= self.polar_climate_width {
            return 1.0;
        }
        if distance <= 0 {
            return 0.0;
        }
        let u = distance as f64 / self.polar_climate_width as f64;
        let edge = self.sample_field(x, z, |p, seed| {
            let rate = if p.is_flat() {
                0.0085
            } else {
                5.0 / self.polar_climate_width as f64
            };
            p.scale(rate).offset(31.0, -57.0).fbm(seed ^ 0x4e91, 3) - 0.5
        });
        (u + 4.0 * u * (1.0 - u) * 0.36 * edge).clamp(0.0, 1.0)
    }

    fn polar_climate_at(&self, x: i32, z: i32) -> f64 {
        let u = self.polar_progress_at(x, z);
        if u >= 1.0 {
            0.0
        } else {
            1.0 - smooth01(u)
        }
    }

    fn polar_material_weight_at(&self, x: i32, z: i32) -> f64 {
        if self.polar_climate_width <= 0 || self.config.generation.has_spherical_poles() {
            return 1.0;
        }
        let u = self.polar_progress_at(x, z);
        if u >= 0.25 {
            1.0
        } else {
            smooth01(u / 0.25)
        }
    }

    fn shape_polar_height(&self, x: i32, z: i32, raw_height: f64) -> f64 {
        let distance = (z + self.half_size).min(self.half_size - 1 - z);
        // The old chart needs a synthetic plateau to join different longitudes.
        // A spherical field already has a single height at each pole.
        if self.config.generation.has_spherical_poles() || distance >= self.polar_climate_width {
            return raw_height;
        }
        let pole_cap = self.polar_height[usize::from(z >= 0)];
        let cap = pole_cap as f64 + 0.5;
        if distance <= 0 {
            return cap;
        }
        let u = self.polar_progress_at(x, z);
        let sea = self.config.sea_level as f64;
        let core_width = (self.polar_climate_width as f64 * 0.1).clamp(2.0, 20.0);
        let core_fade = smooth01(distance as f64 / core_width);
        let undulation = self.sample_field(x, z, polar_undulation_at) * core_fade;

        match self.config.planet_type {
            PlanetType::Life => {
                let relief_keep = smooth01((u - 0.18) / 0.78);
                let basin_keep = smooth01((u - 0.14) / 0.28);
                let tempered = sea
                    + (raw_height - sea).max(0.0) * relief_keep
                    + (raw_height - sea).min(0.0) * basin_keep;
                tempered + ((cap - sea) + undulation) * (1.0 - relief_keep)
            }
            PlanetType::Ice => {
                if pole_cap <= FROZEN_SEA_HEIGHT {
                    FROZEN_SEA_HEIGHT as f64
                        + (raw_height - FROZEN_SEA_HEIGHT as f64) * smooth01((u - 0.12) / 0.84)
                } else {
                    let relief_keep = smooth01((u - 0.18) / 0.78);
                    lerp(cap + undulation * 0.75, raw_height, relief_keep)
                        .max(FROZEN_SEA_HEIGHT as f64)
                }
            }
            PlanetType::Ocean => {
                let shoal = sea - 8.0;
                let island_keep = smooth01((u - 0.28) / 0.70);
                let submerged = if raw_height > shoal {
                    shoal + (raw_height - shoal) * island_keep
                } else {
                    raw_height
                };
                let seabed_keep = smooth01((u - 0.16) / 0.80);
                (sea - 2.0 + (raw_height - (sea - 2.0)).max(0.0) * island_keep).min(lerp(
                    cap + undulation * 0.7,
                    submerged,
                    seabed_keep,
                ))
            }
            PlanetType::Scorched => {
                if (pole_cap as f64) < sea {
                    let shoal = sea - 3.0;
                    let ridge_keep = smooth01((u - 0.26) / 0.72);
                    let submerged = if raw_height > shoal {
                        shoal + (raw_height - shoal) * ridge_keep
                    } else {
                        raw_height
                    };
                    let bed_keep = smooth01((u - 0.16) / 0.80);
                    let blended = lerp(cap + undulation * 0.65, submerged, bed_keep);
                    if u <= 0.22 {
                        blended.min(sea - 1.2)
                    } else {
                        blended
                    }
                } else {
                    let relief_keep = smooth01((u - 0.18) / 0.78);
                    let basin_keep = smooth01((u - 0.16) / 0.30);
                    let tempered = sea
                        + (raw_height - sea).max(0.0) * relief_keep
                        + (raw_height - sea).min(0.0) * basin_keep;
                    tempered + ((cap - sea) + undulation * 0.75) * (1.0 - relief_keep)
                }
            }
            PlanetType::Mineral | PlanetType::Desert => {
                let relief_keep = smooth01((u - 0.18) / 0.78);
                let amp = if self.config.planet_type == PlanetType::Desert {
                    0.7
                } else {
                    0.85
                };
                lerp(cap + undulation * amp, raw_height, relief_keep)
            }
        }
    }

    pub fn life_polar_unfrozen_height_at(&self, x: i32, z: i32) -> i32 {
        let (x, z) = self.canonical_xz(x, z);
        let raw = self.profile_at(x, z).height;
        let shaped = if self.polar_climate_width > 0 {
            self.shape_polar_height(x, z, raw)
        } else {
            raw
        };
        (shaped.floor() as i32).max(2)
    }

    fn effective_latitude_at(&self, x: i32, z: i32) -> f64 {
        if self.surface_size.is_none() {
            return 0.0;
        }
        let (x, z) = self.canonical_xz(x, z);
        let raw_lat = (z as f64 + 0.5).abs() / self.half_size as f64;
        let edge_fade = if raw_lat <= 0.20 {
            0.0
        } else {
            smooth01((raw_lat - 0.20) / 0.08) * self.polar_material_weight_at(x, z)
        };
        if edge_fade == 0.0 {
            raw_lat
        } else {
            (raw_lat + self.sample_field(x, z, climate_edge_noise_at) * 0.045 * edge_fade)
                .clamp(0.0, 1.0)
        }
    }

    fn tropical_relief_weight_at(&self, x: i32, z: i32) -> f64 {
        if self.config.planet_type != PlanetType::Life || self.surface_size.is_none() {
            return 0.0;
        }
        let (x, z) = self.canonical_xz(x, z);
        let raw_lat = (z as f64 + 0.5).abs() / self.half_size as f64;
        if raw_lat <= 0.21 {
            return 1.0;
        }
        if raw_lat >= 0.40 {
            return 0.0;
        }
        1.0 - smooth01((self.effective_latitude_at(x, z) - 0.24) / 0.13)
    }

    pub fn climate_zone_at(&self, x: i32, z: i32) -> ClimateZone {
        if self.surface_size.is_none() {
            return ClimateZone::Tropical;
        }
        let (x, z) = self.canonical_xz(x, z);
        let raw_lat = (z as f64 + 0.5).abs() / self.half_size as f64;
        if raw_lat < 0.27 {
            return ClimateZone::Tropical;
        }
        if raw_lat >= 0.705 {
            return ClimateZone::Frigid;
        }
        let eff_lat = self.effective_latitude_at(x, z);
        if eff_lat < 0.30 {
            ClimateZone::Tropical
        } else if eff_lat < 0.68 {
            ClimateZone::Temperate
        } else {
            ClimateZone::Frigid
        }
    }

    fn is_life_frigid_at(&self, x: i32, z: i32) -> bool {
        if self.config.planet_type != PlanetType::Life || self.surface_size.is_none() {
            return false;
        }
        let (x, z) = self.canonical_xz(x, z);
        let raw_lat = (z as f64 + 0.5).abs() / self.half_size as f64;
        if raw_lat < 0.65 {
            return false;
        }
        if raw_lat >= 0.705 {
            return true;
        }
        self.climate_zone_at(x, z) == ClimateZone::Frigid
    }

    fn life_effective_moisture_at(
        &self,
        x: i32,
        z: i32,
        climate: ClimateZone,
        continent: f64,
    ) -> f64 {
        let mut moisture = self.sample_field(x, z, life_moisture_at);
        moisture -= (continent - 0.48) * 0.16;
        if climate == ClimateZone::Tropical && self.surface_size.is_some() {
            let raw_lat = (z as f64 + 0.5).abs() / self.half_size as f64;
            moisture += (0.14 - raw_lat) * 0.24;
        }
        moisture.clamp(0.0, 1.0)
    }

    fn snow_line_at(&self, x: i32, z: i32) -> f64 {
        let (x, z) = self.canonical_xz(x, z);
        let mut base = (if self.config.planet_type == PlanetType::Ice {
            76
        } else {
            86
        } + DEPTH) as f64;
        if self.config.planet_type == PlanetType::Life && self.surface_size.is_some() {
            let eff_lat = self.effective_latitude_at(x, z);
            if eff_lat < 0.30 {
                return f64::INFINITY;
            }
            if eff_lat < 0.38 {
                base = lerp(
                    (142 + DEPTH) as f64,
                    (85 + DEPTH) as f64,
                    smooth01((eff_lat - 0.30) / 0.08),
                );
            } else if eff_lat < 0.68 {
                base = lerp(
                    (85 + DEPTH) as f64,
                    (82 + DEPTH) as f64,
                    smooth01((eff_lat - 0.38) / 0.30),
                );
            } else {
                base = lerp(
                    (82 + DEPTH) as f64,
                    (72 + DEPTH) as f64,
                    smooth01((eff_lat - 0.68) / 0.06),
                );
            }
        }
        let pw = self.polar_material_weight_at(x, z);
        let line = if pw == 0.0 {
            base
        } else {
            base + self.sample_field(x, z, snow_line_offset_at) * pw
        };
        if self.polar_climate_width <= 0 || self.config.planet_type != PlanetType::Life {
            return line;
        }
        let polar = self.polar_climate_at(x, z);
        if polar > 0.0 {
            lerp(line, (62 + DEPTH) as f64, smooth01(polar / 0.46))
        } else {
            line
        }
    }

    #[inline]
    pub fn is_deepslate_at(&self, x: i32, y: i32, z: i32) -> bool {
        if y <= DEEPSLATE_TOP - 3 {
            return true;
        }
        if y > DEEPSLATE_TOP + 2 {
            return false;
        }
        hash3(x, y, z, self.seed ^ 0x51a7) < (DEEPSLATE_TOP + 2 - y) as f64 / 5.0
    }

    pub fn climate_at(&self, wx: i32, wz: i32) -> (ClimateZone, f64) {
        let (x, z) = self.canonical_xz(wx, wz);
        let zone = self.climate_zone_at(x, z);
        let cont = self.sample_field(x, z, |p, s| self.continentality(p, life_warp(p, s)));
        let moisture = self.life_effective_moisture_at(x, z, zone, cont);
        (zone, moisture)
    }

    fn continentality(&self, p: NoisePoint, warped: NoisePoint) -> f64 {
        let detail = warped
            .scale(0.0028)
            .offset(43.0, -91.0)
            .fbm(self.seed ^ 0x57a1, 4);
        self.continents
            .as_ref()
            .map_or(detail, |c| c.sample(p, detail))
    }

    // Keep biome selection and elevation on exactly the same coastline, including
    // at the longitude seam. A column only needs to evaluate the large fields once.
    fn terrain_profile(&self, p: NoisePoint) -> TerrainProfile {
        let (x, z) = (p.x, p.z);
        let mut land = 0.0;
        let mut lake_cut = 0.0;
        let mut river_cut = 0.0;
        let d = DEPTH as f64;
        let s = self.seed;
        let sea = self.config.sea_level as f64;

        let height = match self.config.planet_type {
            PlanetType::Mineral => {
                let warp_x = (p.scale(0.005).offset(13.0, -29.0).fbm(s ^ 0x2f1a, 2) - 0.5) * 42.0;
                let warp_z = (p.scale(0.005).offset(-41.0, 17.0).fbm(s ^ 0x7c3b, 2) - 0.5) * 42.0;
                let uplift = p
                    .offset(warp_x, warp_z)
                    .scale(0.007)
                    .offset(81.0, -92.0)
                    .fbm(s ^ 0xc538, 4);
                let fold = 1.0
                    - (2.0
                        * p.offset(warp_x, warp_z)
                            .stretch(0.015, 0.014)
                            .fbm(s ^ 0xb2f5, 3)
                        - 1.0)
                        .abs();
                let erosion = p.scale(0.048).fbm(s ^ 0xb58e, 2) - 0.5;
                let rock = 34.0 + d + uplift * 44.0 + fold * fold * fold * 42.0;
                let step = (rock / 7.0).floor() * 7.0;
                step + (rock - step - 2.5).max(0.0) * 1.55 + erosion * 6.0
            }
            PlanetType::Scorched => {
                let warp_x = (p.scale(0.004).offset(19.0, -61.0).fbm(s ^ 0x4f2b, 2) - 0.5) * 34.0;
                let warp_z = (p.scale(0.004).offset(-53.0, 37.0).fbm(s ^ 0xa1d7, 2) - 0.5) * 34.0;
                let warped = p.offset(warp_x, warp_z);
                let basin = warped.scale(0.0048).offset(73.0, -59.0).fbm(s ^ 0x1c9d, 4);
                let ridge = 1.0
                    - (2.0
                        * warped
                            .stretch(0.012, 0.011)
                            .offset(-31.0, 47.0)
                            .fbm(s ^ 0xb7e3, 3)
                        - 1.0)
                        .abs();
                let flow = p.scale(0.027).offset(17.0, -83.0).fbm(s ^ 0x6a4d, 2) - 0.5;
                let crater =
                    smooth01((p.scale(0.006).offset(-49.0, 29.0).fbm(s ^ 0x3e71, 3) - 0.62) / 0.2);
                let mut h =
                    20.0 + d + basin * 36.0 + ridge.powf(2.4) * 50.0 + flow * 8.0 - crater * 14.0;
                let distance = (x - HOME_X as f64).hypot(z - HOME_Z as f64);
                let pad = if p.is_flat() {
                    smooth01(1.0 - distance / 38.0)
                } else {
                    0.0
                };
                h = lerp(h, sea + 10.0 + flow * 4.0, pad * 0.94);
                h
            }
            PlanetType::Ocean => {
                let basin = p.scale(0.004).offset(47.0, 79.0).fbm(s ^ 0xdce5, 4);
                let chain = p.scale(0.005).offset(-82.0, 39.0).fbm(s ^ 0x86cd, 3);
                let peak =
                    1.0 - (2.0 * p.scale(0.012).offset(19.0, -23.0).fbm(s ^ 0x41a7, 3) - 1.0).abs();
                let reef = p.scale(0.028).fbm(s ^ 0x7aed, 3) - 0.5;
                let dx = x - HOME_X as f64;
                let dz = z - HOME_Z as f64;
                let distance = if p.is_flat() {
                    (dx * 0.88 + dz * 0.24).hypot(dz * 1.15)
                } else {
                    f64::INFINITY
                };
                let island_weight = ((distance - 36.0) / 90.0).clamp(0.0, 1.0);
                let mut h = 24.0
                    + d
                    + basin * 24.0
                    + reef * 9.0
                    + (chain - 0.58).max(0.0) * (118.0 + peak * peak * 52.0) * island_weight;
                if distance < 160.0 {
                    let coast = p.scale(0.046).offset(17.0, -37.0).fbm(s ^ 0x31ad, 3) - 0.5;
                    let island = sea + 9.0 + reef * 8.0 - distance * 0.33;
                    h = h.max(island + coast * distance.min(23.0));
                }
                h
            }
            PlanetType::Desert => {
                let basin = p.scale(0.0045).offset(65.0, -71.0).fbm(s ^ 0xa4e8, 4);
                let warp = p.scale(0.009).fbm(s ^ 0x8ccf, 3);
                let mesa = smooth01(
                    (p.scale(0.0035).offset(-31.0, 47.0).fbm(s ^ 0x91e2, 3) - 0.62) / 0.12,
                );
                let wind = x * self.wind_x + z * self.wind_z + warp * 1.5;
                let phase = wind - wind.floor();
                let crest = if phase < 0.68 {
                    phase / 0.68
                } else {
                    (1.0 - phase) / 0.32
                };
                36.0 + d
                    + basin * 18.0
                    + crest * crest * (7.0 + basin * 20.0)
                    + mesa * 24.0
                    + (warp - 0.5) * 6.0
            }
            PlanetType::Ice => FROZEN_SEA_HEIGHT as f64 + frozen_relief_at(p, s).max(0.0),
            PlanetType::Life => {
                let warped = life_warp(p, s);
                let continent = self.continentality(p, warped);
                land = continent;
                if let Some(c) = &self.continents {
                    if continent <= 0.375 {
                        return TerrainProfile {
                            height: sea + c.seabed(p, continent, 0.0),
                            continent,
                            lake_cut,
                            river_cut,
                        };
                    }
                }
                let erosion = warped.scale(0.0042).offset(-61.0, 34.0).fbm(s ^ 0xfa94, 3);
                let ridge1 = 1.0
                    - (2.0 * warped.scale(0.0068).offset(11.0, -19.0).fbm(s ^ 0x8a2d, 4) - 1.0)
                        .abs();
                let ridge2 =
                    1.0 - (2.0 * p.scale(0.016).offset(-29.0, 53.0).fbm(s ^ 0x4c19, 3) - 1.0).abs();
                let rolling = p.scale(0.025).fbm(s ^ 0x1f37, 3) - 0.5;

                let inland = smooth01((continent - 0.38) / 0.24);
                let mut height =
                    sea + (continent - 0.43) * 64.0 + rolling * (10.0 + (1.0 - erosion) * 10.0);

                let mountain_mask = inland * smooth01((0.68 - erosion) / 0.42);
                let alpine_peak = ridge1.powf(2.4) * 64.0 + ridge2.powi(3) * 18.0 * ridge1;
                height += mountain_mask * alpine_peak;

                if let Some(c) = &self.continents {
                    // Keep ridges and small rolling hills from poking through a
                    // broad, almost flat shelf as hundreds of isolated blocks.
                    let shore = (continent - 0.43) * 175.0 + rolling * 4.0;
                    if continent < 0.43 {
                        height = sea + c.seabed(p, continent, shore.max(-5.0));
                    } else {
                        height = lerp(sea + shore, height, smooth01((continent - 0.44) / 0.07));
                        if continent > 0.45 {
                            let before_lake = height;
                            height = sea + c.lake(p, continent, height - sea);
                            lake_cut = before_lake - height;
                        }
                    }
                }

                // Two-layer river valley & U-channel carving
                let r_warp_x = (p.scale(0.004).offset(71.0, -53.0).fbm(s ^ 0x29c4, 2) - 0.5) * 36.0;
                let r_warp_z = (p.scale(0.004).offset(-29.0, 83.0).fbm(s ^ 0x5e18, 2) - 0.5) * 36.0;
                let river_band = (p
                    .offset(r_warp_x, r_warp_z)
                    .scale(0.0034)
                    .offset(95.0, -67.0)
                    .fbm(s ^ 0x1ede, 2)
                    - 0.5)
                    .abs();
                let river_scale = 0.85
                    + 0.55 * p.scale(0.0022).offset(-19.0, 73.0).fbm(s ^ 0x74c2, 2)
                    + (1.0 - inland) * 0.26;
                let regional_rise = ((continent - 0.43) * 64.0).max(0.0) + mountain_mask * 44.0;
                let valley_mask = 1.0 - smooth01((regional_rise - 26.0) / 28.0);
                let channel_mask = 1.0 - smooth01((regional_rise - 14.0) / 19.0);
                let bank_style = p.scale(0.011).offset(-41.0, 67.0).fbm(s ^ 0x3d82, 2);
                let bank_detail =
                    (p.scale(0.065).offset(19.0, -37.0).fbm(s ^ 0x91e4, 2) - 0.5) * 6.0;
                let channel_half = 0.026 * river_scale;
                let valley_half =
                    (0.048 + (1.0 - bank_style) * 0.018 + smooth01(regional_rise / 26.0) * 0.026)
                        * river_scale;
                if valley_mask > 0.0 && river_band < valley_half && height > sea - 10.0 {
                    let raw_bank =
                        sea + 1.8 + (bank_style - 0.3) * 6.2 + rolling * 6.2 + bank_detail;
                    let bank_height = raw_bank.max(sea + 1.0);
                    let valley_t =
                        smooth01((valley_half - river_band) / (valley_half - channel_half))
                            * valley_mask;
                    if height > bank_height {
                        height = lerp(height, bank_height, valley_t);
                    }
                    if channel_mask > 0.0 && river_band < channel_half {
                        let u = river_band / channel_half;
                        let rim_slope = smooth01((1.0 - u) / 0.7);
                        let core_depth = smooth01(1.0 - u);
                        let channel_profile = 0.6 * rim_slope + 0.4 * core_depth;
                        let bed_ripple =
                            (p.scale(0.052).offset(-53.0, 29.0).fbm(s ^ 0x64b9, 2) - 0.5) * 3.8;
                        let river_bed = sea - (6.6 + river_scale * 2.1) + bed_ripple;
                        let carved = lerp(height, river_bed, channel_profile * channel_mask);
                        if carved < height {
                            river_cut = height - carved;
                            height = carved;
                        }
                    }
                }

                // Spawn meadow hill envelope
                let dx = x - HOME_X as f64;
                let dz = z - HOME_Z as f64;
                let distance = (dx * 0.91 + dz * 0.17).hypot(dz);
                let hill = sea + 7.0 + rolling * 8.0;
                let low = hill - distance * 0.22;
                let high = hill + 8.0 + distance * (0.18 + distance * 0.004);
                if p.is_flat() {
                    height.clamp(low, high)
                } else {
                    height
                }
            }
        };
        TerrainProfile {
            height,
            continent: land,
            lake_cut,
            river_cut,
        }
    }

    pub fn height_at(&self, wx: i32, wz: i32) -> i32 {
        // Life-world beds depend on the local biome as well as the relief.
        if self.config.planet_type == PlanetType::Life {
            return self.column_at(wx, wz).height;
        }
        let (x, z) = self.canonical_xz(wx, wz);
        self.natural_surface_at(x, z).0
    }

    fn has_swamp_pool(&self, x: i32, z: i32, height: i32) -> bool {
        if self.sample_field(x, z, swamp_pool_at) <= 0.0 || self.near_waterfall(x, z) {
            return false;
        }
        // Replace the top mud block with water. Leave the downhill lip dry
        // so every connected pool is level and has a bank, even across chunks.
        height == self.config.sea_level
            || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                .into_iter()
                .all(|(dx, dz)| {
                    let (nx, nz) = self.canonical_xz(x + dx, z + dz);
                    self.natural_surface_at(nx, nz).0 >= height
                })
    }

    // Includes the longitude, latitude and ice adjustments, before local features.
    fn natural_surface_at(&self, x: i32, z: i32) -> (i32, f64, Option<FrozenWater>) {
        let profile = self.profile_at(x, z);
        let mut height = profile.height;
        if self.config.planet_type == PlanetType::Life
            && self.surface_size.is_some()
            && height > (64 + DEPTH) as f64
        {
            let tropical = self.tropical_relief_weight_at(x, z);
            if tropical > 0.0 {
                height = (64 + DEPTH) as f64
                    + (height - (64 + DEPTH) as f64) * lerp(1.0, 0.44, tropical);
            }
        }
        if self.polar_climate_width > 0 {
            let distance = (z + self.half_size).min(self.half_size - 1 - z);
            if distance < self.polar_climate_width {
                height = self.shape_polar_height(x, z, height);
            }
        }
        let mut frozen = None;
        if self.config.planet_type == PlanetType::Life
            && height < self.config.sea_level as f64
            && self.is_life_frigid_at(x, z)
        {
            frozen = Some(FrozenWater {
                bed: (height.floor() as i32).max(2),
                origin: profile.water_origin(self.config.sea_level as f64),
            });
            height = self.config.sea_level as f64;
        }
        let soft_start = (HEIGHT - 34) as f64;
        let max_height = (HEIGHT - 10) as f64;
        if height > soft_start {
            let span = max_height - soft_start;
            height = soft_start + span * (1.0 - (-(height - soft_start) / span).exp());
        }
        let h = (height.floor() as i32).clamp(2, HEIGHT - 10);
        (h, profile.continent, frozen)
    }

    pub fn raw_height_at(&self, wx: i32, wz: i32) -> i32 {
        self.height_at(wx, wz)
    }

    pub fn column_at(&self, wx: i32, wz: i32) -> ColumnSample {
        let (x, z) = self.canonical_xz(wx, wz);
        let (mut height, continent, frozen) = self.natural_surface_at(x, z);
        if let Some(c) = self.waterfall_at(x, z, height) {
            height = c.bed;
            if c.water > height {
                return ColumnSample {
                    height,
                    biome_name: c.biome,
                    surface_block: c.material,
                    sub_block: block::STONE,
                    cover_depth: 2,
                    climate: self.climate_zone_at(x, z),
                    moisture: 0.7,
                    has_ice_cap: false,
                    ice_depth: 0,
                    water_color: WaterColor::RIVER,
                    under_water_depth: c.water - height,
                    snow_layers: 0,
                };
            }
            // Dry banks keep the surrounding biome's material and cover.
        }

        let sea = self.config.sea_level;
        match self.config.planet_type {
            PlanetType::Life => {
                // Freezing changes the surface material, not the water body's origin.
                if let Some(FrozenWater { bed, origin }) = frozen {
                    let ice_depth = if sea - bed >= 4 && self.polar_climate_at(x, z) >= 0.58 {
                        2
                    } else {
                        1
                    };
                    let under_water_depth = (sea - ice_depth - bed).max(0);
                    return ColumnSample {
                        height,
                        biome_name: origin.frozen_name(),
                        surface_block: block::ICE,
                        sub_block: block::ICE,
                        cover_depth: ice_depth,
                        climate: ClimateZone::Frigid,
                        moisture: 0.5,
                        has_ice_cap: true,
                        ice_depth,
                        water_color: match origin {
                            WaterOrigin::Ocean => WaterColor::sea(ClimateZone::Frigid),
                            _ => WaterColor::RIVER,
                        },
                        under_water_depth,
                        snow_layers: 0,
                    };
                }

                let snow_line = self.snow_line_at(x, z);
                if self.polar_climate_width > 0 {
                    let polar = self.polar_climate_at(x, z);
                    if polar >= 0.46 && height > sea {
                        let is_ridge = (height as f64) >= snow_line;
                        return ColumnSample {
                            height,
                            biome_name: if is_ridge { "雪岭" } else { "雪原" },
                            surface_block: block::SNOW,
                            sub_block: if is_ridge { block::SNOW } else { block::ICE },
                            cover_depth: if is_ridge { 4 } else { 3 },
                            climate: ClimateZone::Frigid,
                            moisture: 0.3,
                            has_ice_cap: false,
                            ice_depth: 0,
                            water_color: WaterColor::sea(ClimateZone::Frigid),
                            under_water_depth: 0,
                            snow_layers: 1,
                        };
                    }
                }

                if (height as f64) >= snow_line {
                    return ColumnSample {
                        height,
                        biome_name: "雪岭",
                        surface_block: block::SNOW,
                        sub_block: block::SNOW,
                        cover_depth: 4,
                        climate: self.climate_zone_at(x, z),
                        moisture: 0.4,
                        has_ice_cap: false,
                        ice_depth: 0,
                        water_color: WaterColor::RIVER,
                        under_water_depth: 0,
                        snow_layers: 1,
                    };
                }

                let rock_line = lerp(
                    (70 + DEPTH) as f64,
                    (82 + DEPTH) as f64,
                    self.tropical_relief_weight_at(x, z),
                );
                if (height as f64) >= rock_line {
                    let gravel_peak = (height as f64) >= rock_line + 4.0
                        && self.polar_climate_at(x, z) == 0.0
                        && self.sample_field(x, z, mountain_gravel_at) >= 0.64;
                    return ColumnSample {
                        height,
                        biome_name: if gravel_peak {
                            "砾石山顶"
                        } else {
                            "岩岭"
                        },
                        surface_block: if gravel_peak {
                            block::GRAVEL
                        } else if self.ridge_coal(x, height, z) {
                            block::COAL_ORE
                        } else {
                            block::STONE
                        },
                        sub_block: block::STONE,
                        cover_depth: if gravel_peak { 2 } else { 1 },
                        climate: self.climate_zone_at(x, z),
                        moisture: 0.4,
                        has_ice_cap: false,
                        ice_depth: 0,
                        water_color: WaterColor::RIVER,
                        under_water_depth: 0,
                        snow_layers: 0,
                    };
                }

                let climate = self.climate_zone_at(x, z);
                let mut moisture = self.life_effective_moisture_at(x, z, climate, continent);
                let variant = self.sample_field(x, z, life_variant_at);
                let spawn_dist = ((x - HOME_X) as f64).hypot((z - HOME_Z) as f64);
                if spawn_dist < 64.0 {
                    let safe = smooth01(1.0 - spawn_dist / 64.0);
                    moisture = lerp(moisture, moisture.clamp(0.56, 0.76), safe);
                }
                let coast = if self.continents.is_some() {
                    0.43
                } else {
                    0.39
                };
                let water_color =
                    WaterColor::life(climate, continent - coast, moisture, variant, height - sea);
                if (sea..=sea + 7).contains(&height) && moisture >= 0.67 {
                    let swamp = match climate {
                        ClimateZone::Tropical if spawn_dist >= 56.0 && variant < 0.39 => {
                            Some("热带沼泽")
                        }
                        ClimateZone::Temperate if variant < 0.36 => Some("温带沼泽"),
                        _ => None,
                    };
                    if let Some(biome_name) = swamp {
                        let depth = i32::from(self.has_swamp_pool(x, z, height));
                        return ColumnSample {
                            height: height - depth,
                            biome_name,
                            surface_block: block::MUD,
                            sub_block: block::MUD,
                            cover_depth: 3,
                            climate,
                            moisture,
                            has_ice_cap: false,
                            ice_depth: 0,
                            water_color,
                            under_water_depth: depth,
                            snow_layers: 0,
                        };
                    }
                }

                // Water & shore classification
                if height <= sea + 3 {
                    let patch = self.sample_field(x, z, shore_patch_at);
                    let rock = self.sample_field(x, z, shore_rock_at);
                    let inland_water = continent >= coast;
                    if height < sea {
                        // Inland rivers & lakes are NEVER labeled as oceans!
                        if inland_water {
                            let (bname, top, sub, depth) =
                                if patch >= 0.63 || (patch >= 0.56 && rock > 0.64) {
                                    ("岩石河床", block::STONE, block::STONE, 2)
                                } else if patch >= 0.48 {
                                    ("砾石河床", block::GRAVEL, block::STONE, 3)
                                } else if patch < 0.42 {
                                    let top = if rock > 0.51 {
                                        block::CLAY
                                    } else {
                                        block::SILT
                                    };
                                    ("泥质河床", top, block::CLAY, 3)
                                } else {
                                    ("沙质河床", block::SAND, block::CLAY, 3)
                                };
                            return ColumnSample {
                                height,
                                biome_name: bname,
                                surface_block: top,
                                sub_block: sub,
                                cover_depth: depth,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: (sea - height).max(0),
                                snow_layers: 0,
                            };
                        }
                        if climate == ClimateZone::Tropical {
                            let (top, sub, depth) = if patch >= 0.76 {
                                (block::STONE, block::STONE, 2)
                            } else if patch >= 0.52 {
                                (block::GRAVEL, block::STONE, 3)
                            } else {
                                (block::SAND, block::SAND, 3)
                            };
                            return ColumnSample {
                                height,
                                biome_name: "热带海洋",
                                surface_block: top,
                                sub_block: sub,
                                cover_depth: depth,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: (sea - height).max(0),
                                snow_layers: 0,
                            };
                        }
                        if climate == ClimateZone::Temperate {
                            let (top, sub, depth) = if patch >= 0.78 {
                                (block::STONE, block::STONE, 2)
                            } else if patch < 0.32 {
                                (block::SAND, block::SAND, 3)
                            } else {
                                (block::GRAVEL, block::STONE, 3)
                            };
                            return ColumnSample {
                                height,
                                biome_name: "温带海洋",
                                surface_block: top,
                                sub_block: sub,
                                cover_depth: depth,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: (sea - height).max(0),
                                snow_layers: 0,
                            };
                        }
                        return ColumnSample {
                            height,
                            biome_name: "冰封海洋",
                            surface_block: block::ICE,
                            sub_block: block::ICE,
                            cover_depth: 2,
                            climate,
                            moisture,
                            has_ice_cap: true,
                            ice_depth: 1,
                            water_color,
                            under_water_depth: (sea - height).max(0),
                            snow_layers: 0,
                        };
                    }

                    if !inland_water {
                        if patch >= 0.72 || (height <= sea + 2 && rock > 0.74) {
                            return ColumnSample {
                                height,
                                biome_name: "乱石岸",
                                surface_block: block::STONE,
                                sub_block: block::STONE,
                                cover_depth: 2,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: 0,
                                snow_layers: 0,
                            };
                        }
                        if height <= sea + 1 && patch < 0.22 {
                            return ColumnSample {
                                height,
                                biome_name: "泥岸",
                                surface_block: block::DIRT,
                                sub_block: block::DIRT,
                                cover_depth: 3,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: 0,
                                snow_layers: 0,
                            };
                        }
                        if height <= sea + 1 {
                            return ColumnSample {
                                height,
                                biome_name: "沙岸",
                                surface_block: block::SAND,
                                sub_block: block::SAND,
                                cover_depth: 3,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: 0,
                                snow_layers: 0,
                            };
                        }
                    } else {
                        if (height <= sea + 3 && patch >= 0.66)
                            || (height <= sea + 2 && rock > 0.68)
                        {
                            return ColumnSample {
                                height,
                                biome_name: "乱石岸",
                                surface_block: block::STONE,
                                sub_block: block::STONE,
                                cover_depth: 2,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: 0,
                                snow_layers: 0,
                            };
                        }
                        if height <= sea + 2 && patch < 0.39 {
                            return ColumnSample {
                                height,
                                biome_name: "泥岸",
                                surface_block: block::DIRT,
                                sub_block: block::DIRT,
                                cover_depth: 3,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: 0,
                                snow_layers: 0,
                            };
                        }
                        if height <= sea + 1 && (0.39..0.57).contains(&patch) {
                            return ColumnSample {
                                height,
                                biome_name: "沙岸",
                                surface_block: block::SAND,
                                sub_block: block::SAND,
                                cover_depth: 3,
                                climate,
                                moisture,
                                has_ice_cap: false,
                                ice_depth: 0,
                                water_color,
                                under_water_depth: 0,
                                snow_layers: 0,
                            };
                        }
                    }
                }

                let (bname, surf, sub, depth) = match climate {
                    ClimateZone::Tropical => {
                        if moisture < 0.34 {
                            if variant >= 0.62 {
                                ("热带红漠", block::RED_SAND, block::RED_SAND, 5)
                            } else {
                                ("热带沙漠", block::SAND, block::SAND, 5)
                            }
                        } else if moisture < 0.54 {
                            ("热带草原", block::SAVANNA_GRASS, block::DIRT, 4)
                        } else if moisture < 0.70 {
                            ("热带季雨林", block::GRASS, block::DIRT, 4)
                        } else {
                            ("热带雨林", block::GRASS, block::DIRT, 4)
                        }
                    }
                    ClimateZone::Temperate => {
                        if moisture < 0.21 {
                            ("温带荒原", block::GRASS, block::DIRT, 3)
                        } else if height > sea && self.in_flower_field(x, z) {
                            ("花海", block::GRASS, block::DIRT, 4)
                        } else if moisture < 0.45 {
                            ("温带草原", block::GRASS, block::DIRT, 4)
                        } else if variant >= 0.76 {
                            ("黑森林", block::GRASS, block::DIRT, 4)
                        } else if variant >= 0.54 {
                            ("杨树林", block::GRASS, block::DIRT, 4)
                        } else if variant >= 0.30 {
                            ("白桦林", block::GRASS, block::DIRT, 4)
                        } else {
                            ("温带阔叶林", block::GRASS, block::DIRT, 4)
                        }
                    }
                    ClimateZone::Frigid => {
                        let polar_lat = self
                            .surface_size
                            .map(|_| (z as f64 + 0.5).abs() / self.half_size as f64)
                            .unwrap_or(0.75);
                        let cold_lat = smooth01((polar_lat - 0.68) / 0.24);
                        if (cold_lat >= 0.68 && moisture < 0.46) || moisture < 0.19 {
                            ("冻土层", block::PERMAFROST, block::PERMAFROST, 5)
                        } else if (cold_lat >= 0.48 && moisture < 0.64) || moisture < 0.34 {
                            ("寒带苔原", block::TUNDRA_MOSS, block::PERMAFROST, 4)
                        } else if moisture < 0.57 {
                            ("寒带草原", block::GRASS, block::DIRT, 3)
                        } else {
                            ("针叶林", block::PODZOL, block::DIRT, 4)
                        }
                    }
                };
                ColumnSample {
                    height,
                    biome_name: bname,
                    surface_block: surf,
                    sub_block: sub,
                    cover_depth: depth,
                    climate,
                    moisture,
                    has_ice_cap: false,
                    ice_depth: 0,
                    water_color,
                    under_water_depth: 0,
                    snow_layers: 0,
                }
            }
            PlanetType::Mineral => {
                let rocky = lerp(
                    0.5,
                    self.sample_field(x, z, mineral_rock_at),
                    self.polar_material_weight_at(x, z),
                );
                let (bname, surf, depth) = if height >= 68 + DEPTH {
                    if rocky >= 0.72 {
                        ("岩石山", block::STONE, 2)
                    } else {
                        ("断崖台地", block::GRAVEL, 3)
                    }
                } else if rocky >= 0.72 {
                    ("岩石平原", block::STONE, 3)
                } else {
                    ("砾石荒原", block::GRAVEL, 3)
                };
                ColumnSample {
                    height,
                    biome_name: bname,
                    surface_block: surf,
                    sub_block: if surf == block::GRAVEL {
                        block::GRAVEL
                    } else {
                        block::STONE
                    },
                    cover_depth: depth,
                    climate: ClimateZone::Temperate,
                    moisture: 0.0,
                    has_ice_cap: false,
                    ice_depth: 0,
                    water_color: WaterColor::OCEAN,
                    under_water_depth: 0,
                    snow_layers: 0,
                }
            }
            PlanetType::Ocean => {
                let gravel = lerp(
                    0.5,
                    self.sample_field(x, z, seabed_gravel_at),
                    self.polar_material_weight_at(x, z),
                );
                let basin_depth = if self.config.generation.has_deep_oceans() {
                    DEEP_OCEAN_DEPTH
                } else {
                    16
                };
                let (bname, surf, sub, depth) = if height <= sea - basin_depth {
                    if gravel >= 0.6 {
                        ("砾石海床", block::GRAVEL, block::STONE, 2)
                    } else {
                        ("深海海盆", block::SAND, block::SAND, 1)
                    }
                } else if height < sea {
                    // Steep outer island slopes shed fine sand into the basin.
                    if gravel >= 0.66 || height <= sea - 24 {
                        ("砾石海床", block::GRAVEL, block::STONE, 2)
                    } else {
                        ("浅海", block::SAND, block::SAND, 3)
                    }
                } else if height <= sea + 3 {
                    ("沙岸", block::SAND, block::SAND, 3)
                } else {
                    ("岩石岛", block::STONE, block::STONE, 1)
                };
                ColumnSample {
                    height,
                    biome_name: bname,
                    surface_block: surf,
                    sub_block: sub,
                    cover_depth: depth,
                    climate: self.climate_zone_at(x, z),
                    moisture: 1.0,
                    has_ice_cap: false,
                    ice_depth: 0,
                    water_color: WaterColor::OCEAN,
                    under_water_depth: (sea - height).max(0),
                    snow_layers: 0,
                }
            }
            PlanetType::Desert => ColumnSample {
                height,
                biome_name: if height >= 48 + DEPTH {
                    "沙丘"
                } else {
                    "沙丘谷地"
                },
                surface_block: block::SAND,
                sub_block: block::SAND,
                cover_depth: 5,
                climate: ClimateZone::Tropical,
                moisture: 0.0,
                has_ice_cap: false,
                ice_depth: 0,
                water_color: WaterColor::OCEAN,
                under_water_depth: 0,
                snow_layers: 0,
            },
            PlanetType::Ice => {
                let is_sea = height <= FROZEN_SEA_HEIGHT;
                let snow_line = self.snow_line_at(x, z);
                let is_river = !is_sea
                    && height <= FROZEN_SEA_HEIGHT + 7
                    && self.polar_climate_at(x, z) < 0.65
                    && self.sample_field(x, z, frozen_river_offset_at).abs() < 0.044;
                let water_depth = if is_sea {
                    let relief = self.sample_field(x, z, frozen_relief_at);
                    3 + (smooth01(-relief / 14.0) * 9.0).floor() as i32
                } else if is_river {
                    4
                } else {
                    0
                };
                let (bname, surf, sub, cover_depth) = if is_sea {
                    ("冰封海洋", block::ICE, block::ICE, 2)
                } else if is_river {
                    ("冰封河道", block::ICE, block::ICE, 1)
                } else if (height as f64) >= snow_line {
                    ("雪岭", block::SNOW, block::SNOW, 4)
                } else if height >= 62 + DEPTH {
                    ("冰川", block::ICE, block::ICE, 7)
                } else {
                    ("雪原", block::SNOW, block::ICE, 3)
                };
                ColumnSample {
                    height,
                    biome_name: bname,
                    surface_block: surf,
                    sub_block: sub,
                    cover_depth,
                    climate: ClimateZone::Frigid,
                    moisture: 0.2,
                    has_ice_cap: is_sea || is_river,
                    ice_depth: if is_sea {
                        2
                    } else if is_river {
                        1
                    } else {
                        0
                    },
                    water_color: if is_river {
                        WaterColor::RIVER
                    } else {
                        WaterColor::sea(ClimateZone::Frigid)
                    },
                    under_water_depth: water_depth,
                    snow_layers: if is_sea || is_river || bname == "冰川" {
                        0
                    } else {
                        1
                    },
                }
            }
            PlanetType::Scorched => {
                let polar = self.polar_material_weight_at(x, z);
                let rock = lerp(0.5, self.sample_field(x, z, scorched_rock_at), polar);
                let patch = lerp(0.5, self.sample_field(x, z, scorched_patch_at), polar);
                let vent = lerp(0.0, self.sample_field(x, z, scorched_vent_at), polar);
                let (bname, surf, sub, depth) = if height < sea {
                    ("熔岩海床", block::BLACKSTONE, block::BLACKSTONE, 2)
                } else if height <= sea + 2 && vent > 0.34 {
                    ("岩浆海岸", block::MAGMA_BLOCK, block::BLACKSTONE, 2)
                } else if vent >= 0.76 {
                    ("岩浆原", block::MAGMA_BLOCK, block::BLACKSTONE, 2)
                } else if height >= 72 + DEPTH {
                    if rock >= 0.56 {
                        ("花岗岩山", block::GRANITE, block::GRANITE, 2)
                    } else {
                        ("玄武岩岭", block::BASALT, block::BASALT, 3)
                    }
                } else if patch >= 0.76 {
                    ("花岗岩平原", block::GRANITE, block::GRANITE, 3)
                } else if patch <= 0.24 {
                    ("砾石原", block::GRAVEL, block::GRAVEL, 3)
                } else if rock >= 0.44 {
                    ("玄武岩原", block::BASALT, block::BASALT, 4)
                } else {
                    ("黑石平原", block::BLACKSTONE, block::BLACKSTONE, 3)
                };
                ColumnSample {
                    height,
                    biome_name: bname,
                    surface_block: surf,
                    sub_block: sub,
                    cover_depth: depth,
                    climate: ClimateZone::Tropical,
                    moisture: 0.0,
                    has_ice_cap: false,
                    ice_depth: 0,
                    water_color: WaterColor::OCEAN,
                    under_water_depth: 0,
                    snow_layers: 0,
                }
            }
        }
    }

    pub(crate) fn double_grass_at(&self, x: i32, z: i32) -> bool {
        // Independent of species and density, so existing patches keep their roots.
        hash2(x, z, self.seed ^ 0x5a37) < 0.25
    }

    fn plant_at(&self, x: i32, z: i32, col: &ColumnSample) -> (u8, i32) {
        if col.biome_name == "花海" {
            let plant = self.meadow_plant(x, z);
            return (plant, i32::from(plant != block::AIR));
        }
        let r = hash2(x, z, self.seed ^ 0xc057) / self.config.richness.plant_density();
        let kind = hash2(x, z, self.seed ^ 0x895b);
        let flower = || {
            let flowers = &crate::dyes::FLOWERS;
            let roll = crate::noise::hash2_u32(x, z, self.seed ^ 0x9f64);
            flowers[roll as usize % flowers.len()].0
        };
        let id = match col.biome_name {
            "热带沙漠" | "热带红漠" if r < 0.08 => {
                return (block::CACTUS, 2 + (kind * 2.0) as i32)
            }
            "热带沙漠" | "热带红漠" if r < 0.22 => block::DEAD_BUSH,
            "热带沼泽" | "温带沼泽" if r < 1.15 => {
                if kind >= 0.72 {
                    block::FERN
                } else if kind >= 0.5 {
                    block::TALL_GRASS
                } else {
                    block::REED
                }
            }
            "热带雨林" | "热带季雨林" if r < 1.45 => {
                if kind >= 0.86 {
                    flower()
                } else if kind >= 0.46 {
                    block::TALL_GRASS
                } else {
                    block::FERN
                }
            }
            "热带草原" if r < 0.95 => {
                if kind >= 0.9 {
                    block::DEAD_BUSH
                } else {
                    block::TALL_GRASS
                }
            }
            "针叶林" if r < 0.75 => {
                if kind < 0.65 {
                    block::FERN
                } else {
                    block::TALL_GRASS
                }
            }
            "寒带草原" if r < 0.55 => {
                if kind >= 0.85 {
                    block::DEAD_BUSH
                } else {
                    block::TALL_GRASS
                }
            }
            "寒带苔原" if r < 0.30 => {
                if kind < 0.55 {
                    block::FERN
                } else {
                    block::DEAD_BUSH
                }
            }
            "冻土层" if r < 0.08 => block::DEAD_BUSH,
            "温带荒原" if r < 0.65 => {
                if kind >= 0.75 {
                    block::DEAD_BUSH
                } else {
                    block::TALL_GRASS
                }
            }
            "温带荒原" | "寒带草原" => return (block::AIR, 0),
            _ if col.surface_block == block::GRASS && r < 1.0 => {
                if kind >= 0.88 {
                    flower()
                } else if col.biome_name == "黑森林" && kind < 0.35 {
                    block::FERN
                } else {
                    block::TALL_GRASS
                }
            }
            _ => return (block::AIR, 0),
        };
        (id, 1)
    }

    pub fn generate_chunk(&self, cx: i32, cz: i32) -> crate::trees::GeneratedChunk {
        let mut data = vec![block::AIR; CHUNK_VOLUME];
        let mut water_colors = Vec::with_capacity((CHUNK * CHUNK) as usize);
        let x0 = cx * CHUNK;
        let z0 = cz * CHUNK;
        let is_mine = self.config.planet_type.is_mine_type();
        let entrances = self.cave_entrances(cx, cz);
        let mouth_coal = !entrances.is_empty()
            && !matches!(
                self.config.planet_type,
                PlanetType::Mineral | PlanetType::Scorched
            );
        let mut openings = Vec::new();
        let mut tall_grass = Vec::new();
        let mut lowest_rock_top = HEIGHT;
        for lz in 0..16 {
            for lx in 0..16 {
                let (wx, wz) = self.canonical_xz(x0 + lx as i32, z0 + lz as i32);
                let col = self.column_at(wx, wz);
                water_colors.push(col.water_color);
                let water = col.fluid_level(self.config.sea_level);
                let h = col.height;
                let column = lz * 16 + lx;
                let cover_base = (h - col.cover_depth).max(0);
                let stone_top = if col.has_ice_cap {
                    (cover_base - col.under_water_depth).max(0)
                } else {
                    cover_base
                };
                lowest_rock_top = lowest_rock_top.min(stone_top);
                self.fill_rock(&mut data, column, wx, wz, &col, stone_top);
                for y in stone_top + 1..=cover_base {
                    data[column + y as usize * 256] = block::WATER;
                }
                for y in cover_base + 1..=h {
                    let lens = matches!(col.surface_block, block::TUNDRA_MOSS | block::PERMAFROST)
                        && y == cover_base + 1
                        && hash2(wx, wz, self.seed ^ 0x71e3) < 0.42;
                    data[column + y as usize * 256] = if lens {
                        block::ICE
                    } else if y == h || (col.biome_name == "雪原" && y >= h - 1) {
                        col.surface_block
                    } else {
                        col.sub_block
                    };
                }
                for y in h + 1..=water {
                    data[column + y as usize * 256] =
                        if self.config.planet_type == PlanetType::Scorched {
                            block::LAVA
                        } else {
                            block::WATER
                        };
                }

                if col.under_water_depth > 0 {
                    self.aquatic_column(&mut data[column..], wx, wz, &col);
                }

                if let Some(floor) =
                    self.carve_entrances(&entrances, &mut data[column..], wx, wz, &col)
                {
                    if mouth_coal {
                        openings.push((lx as i32, lz as i32, floor, h));
                    }
                    continue;
                }

                // Snow layer or vegetation on dry ground
                if col.snow_layers > 0 && h + 1 < HEIGHT - 1 {
                    let top_idx = (h + 1) as usize * 256 + lz * 16 + lx;
                    if data[top_idx] == block::AIR {
                        data[top_idx] = block::SNOW_LAYER;
                    }
                } else if self.config.planet_type == PlanetType::Life && h > water {
                    let (id, n) = self.plant_at(wx, wz, &col);
                    for y in h + 1..=h + n {
                        data[column + y as usize * 256] = id;
                    }
                    if id == block::TALL_GRASS && h + 2 < HEIGHT && self.double_grass_at(wx, wz) {
                        tall_grass.push(column + (h + 1) as usize * 256);
                    }
                } else if self.config.planet_type == PlanetType::Desert
                    && self.desert_has_life
                    && col.biome_name == "沙丘谷地"
                    && hash2(wx, wz, self.seed ^ 0xd569) < 0.008
                {
                    let count = 2 + (hash2(wx, wz, self.seed ^ 0x4ec1) * 2.0) as i32;
                    for y in h + 1..=h + count {
                        data[column + y as usize * 256] = block::CACTUS;
                    }
                }
            }
        }

        self.place_lava_pool(&mut data, x0, z0, lowest_rock_top);
        // Continuous tunnel-wall ore veins for desert / ice / ocean
        if is_mine {
            self.place_ore_veins(&mut data, cx, cz);
        }
        if mouth_coal {
            self.bordering_openings(&entrances, x0, z0, &mut openings);
            self.place_mouth_coal(&mut data, x0, z0, &openings);
        }

        let mut result = crate::trees::GeneratedChunk::from(data);
        result.water_colors = water_colors;
        if self.config.planet_type == PlanetType::Life {
            self.generate_trees(&mut result, cx, cz, &entrances);
            // Trees and saplings can replace either half of a prospective clump.
            for base in tall_grass {
                if result[base] == block::TALL_GRASS && result[base + 256] == block::AIR {
                    result.data[base + 256] = block::TALL_GRASS;
                }
            }
        }
        result
    }
}
