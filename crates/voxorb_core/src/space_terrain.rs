//! Procedural orbital surface map generator.
//! Samples the actual `PlanetTerrain` at equirectangular coordinates so every planet and moon
//! rendered in 3D space faithfully reflects its real biomes, coastlines, oceans, snow caps, lava, and clouds.

use crate::block_ids::block;
use crate::galaxy::CelestialBody;
use crate::planets::{Generation, PlanetTerrain, PlanetType};
use crate::terrain_common::DEPTH;

pub const ORBITAL_MAP_WIDTH: usize = 256;
pub const ORBITAL_MAP_HEIGHT: usize = 128;

const WATER: [[u8; 3]; 2] = [[18, 53, 116], [54, 148, 167]];
const PLANTS: [[u8; 3]; 2] = [[35, 91, 54], [133, 158, 74]];
const BEACH: [[u8; 3]; 2] = [[199, 178, 129], [232, 223, 182]];
const SOIL: [[u8; 3]; 2] = [[106, 80, 54], [154, 118, 82]];
const DUNES: [[u8; 3]; 2] = [[154, 96, 52], [238, 204, 138]];
const ROCK: [[u8; 3]; 2] = [[72, 80, 94], [166, 158, 143]];
const GRAVEL: [[u8; 3]; 2] = [[86, 82, 78], [160, 153, 143]];
const ICE: [[u8; 3]; 2] = [[106, 169, 209], [174, 218, 240]];
const SNOW: [[u8; 3]; 2] = [[203, 223, 238], [245, 249, 255]];
const LAVA: [[u8; 3]; 2] = [[168, 38, 10], [255, 196, 54]];
const BLACKSTONE: [[u8; 3]; 2] = [[32, 27, 38], [70, 58, 74]];
const BASALT: [[u8; 3]; 2] = [[48, 52, 62], [100, 104, 116]];
const GRANITE: [[u8; 3]; 2] = [[112, 76, 68], [190, 158, 148]];
const MAGMA: [[u8; 3]; 2] = [[54, 15, 10], [240, 92, 22]];
const MUD: [[u8; 3]; 2] = [[62, 56, 54], [94, 84, 78]];
const RED_SAND: [[u8; 3]; 2] = [[170, 92, 46], [218, 132, 72]];
const SAVANNA: [[u8; 3]; 2] = [[124, 130, 54], [174, 168, 76]];
const PODZOL: [[u8; 3]; 2] = [[82, 68, 42], [126, 94, 56]];
const PERMAFROST: [[u8; 3]; 2] = [[86, 90, 98], [134, 146, 162]];
const TUNDRA: [[u8; 3]; 2] = [[88, 110, 82], [136, 152, 122]];

#[inline]
fn lerp_rgb(pal: [[u8; 3]; 2], t: f64) -> [f64; 3] {
    let s = t.clamp(0.0, 1.0);
    [
        pal[0][0] as f64 * (1.0 - s) + pal[1][0] as f64 * s,
        pal[0][1] as f64 * (1.0 - s) + pal[1][1] as f64 * s,
        pal[0][2] as f64 * (1.0 - s) + pal[1][2] as f64 * s,
    ]
}

/// Samples the visible orbital terrain color `[r, g, b]` in `0..=255` at world `(x, z)`.
pub fn sample_visible_terrain_rgb(terrain: &PlanetTerrain, x: i32, z: i32) -> [f64; 3] {
    let col = terrain.column_at(x, z);
    let elev = col.height as f64;
    let sea = terrain.config.sea_level as f64;
    let ptype = terrain.config.planet_type;

    let level = col.fluid_level(terrain.config.sea_level) as f64;
    if elev < level {
        if ptype == PlanetType::Scorched {
            return lerp_rgb(LAVA, 0.82);
        }
        let depth = level - elev;
        let blend =
            if ptype == PlanetType::Life && terrain.config.generation == Generation::Continents {
                // Keep continental shelves distinguishable from abyssal plains from orbit.
                1.0 - 0.45 * (depth / 12.0).min(1.0) - 0.55 * depth / 52.0
            } else {
                1.0 - depth / 12.0
            };
        return lerp_rgb(WATER, blend);
    }

    let (pal, blend) = match col.surface_block {
        block::GRASS => (PLANTS, (elev - sea) / 23.0),
        block::SAND => {
            if ptype == PlanetType::Desert || col.biome_name == "热带沙漠" {
                (DUNES, (elev - 11.0 - DEPTH as f64) / 23.0)
            } else {
                (BEACH, (elev - sea) / 14.0)
            }
        }
        block::RED_SAND => (RED_SAND, (elev - sea) / 18.0),
        block::SAVANNA_GRASS => (SAVANNA, (elev - sea) / 22.0),
        block::MUD => (MUD, (elev - sea) / 8.0),
        block::PODZOL => (PODZOL, (elev - sea) / 20.0),
        block::PERMAFROST => (PERMAFROST, (elev - sea) / 22.0),
        block::TUNDRA_MOSS => (TUNDRA, (elev - sea) / 22.0),
        block::DIRT => (SOIL, (elev - sea) / 10.0),
        block::GRAVEL => (GRAVEL, (elev - sea) / 20.0),
        block::ICE => (ICE, (elev - 14.0 - DEPTH as f64) / 42.0),
        block::SNOW => (SNOW, (elev - 14.0 - DEPTH as f64) / 42.0),
        block::BLACKSTONE => (BLACKSTONE, (elev - sea) / 24.0),
        block::BASALT => (BASALT, (elev - sea) / 26.0),
        block::GRANITE => (GRANITE, (elev - sea) / 24.0),
        block::MAGMA_BLOCK => (MAGMA, 0.8),
        _ => (ROCK, (elev - 14.0 - DEPTH as f64) / 42.0),
    };
    lerp_rgb(pal, blend)
}

/// Generates a crisp RGBA8 equirectangular terrain albedo map (`width x height`) for a celestial body.
/// High-frequency surface detail, 3D clouds, lighting, Fresnel rim, and celestial eclipse shadows
/// are evaluated per-pixel in `planet_surface.wgsl`.
pub fn build_orbital_surface_map(body: &CelestialBody, width: usize, height: usize) -> Vec<u8> {
    let terrain = PlanetTerrain::new(body.seed, body.config, Some(body.size_blocks));
    let mut pixels = vec![0u8; width * height * 4];

    let size_f = body.size_blocks as f64;
    let half = body.size_blocks / 2;
    let grid_coord = |pixel: usize, count: usize| -> i32 {
        (((pixel as f64 + 0.5) / count as f64 - 0.5) * size_f).floor() as i32
    };
    let columns: Vec<i32> = (0..width).map(|c| grid_coord(c, width)).collect();

    for row in 0..height {
        let z = if height < 2 {
            grid_coord(row, height)
        } else if row == 0 {
            -half
        } else if row == height - 1 {
            half - 1
        } else {
            grid_coord(row, height)
        };

        for (col_i, &x) in columns.iter().enumerate() {
            let rgb = sample_visible_terrain_rgb(&terrain, x, z);
            let off = (row * width + col_i) * 4;
            pixels[off] = rgb[0].round().clamp(0.0, 255.0) as u8;
            pixels[off + 1] = rgb[1].round().clamp(0.0, 255.0) as u8;
            pixels[off + 2] = rgb[2].round().clamp(0.0, 255.0) as u8;
            pixels[off + 3] = 255;
        }
    }

    pixels
}
