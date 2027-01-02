//! Procedural orbital surface map generator.
//! The longitude atlas and both orthographic polar caps sample the same voxel columns.

use crate::block_ids::block;
use crate::galaxy::CelestialBody;
use crate::planets::{ColumnSample, PlanetTerrain, PlanetType, DEEP_OCEAN_DEPTH};
use crate::terrain_common::DEPTH;
use crate::water::WATER_TINT_DEPTH;
use std::f64::consts::{PI, TAU};

pub const ORBITAL_MAP_WIDTH: usize = 256;
pub const ORBITAL_MAP_HEIGHT: usize = 128;

const DEEP_WATER: [u8; 3] = [18, 53, 116];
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
    column_rgb(terrain, &col)
}

/// Orbital albedo for callers that also need the column's climate.
pub fn column_rgb(terrain: &PlanetTerrain, col: &ColumnSample) -> [f64; 3] {
    let elev = col.height as f64;
    let sea = terrain.config.sea_level as f64;
    let ptype = terrain.config.planet_type;

    let level = col.fluid_level(terrain.config.sea_level) as f64;
    if elev < level {
        if ptype == PlanetType::Scorched {
            return lerp_rgb(LAVA, 0.82);
        }
        let depth = level - elev;
        let blend = if terrain.config.generation.has_deep_oceans()
            && col.water_body() == Some(crate::planets::WaterBody::Marine)
        {
            let basin = f64::from(DEEP_OCEAN_DEPTH);
            if depth > basin {
                let t = (depth - basin) / (f64::from(WATER_TINT_DEPTH) - basin);
                return lerp_rgb([DEEP_WATER, [6, 20, 57]], t);
            }
            1.0 - 0.45 * (depth / 12.0).min(1.0) - 0.55 * depth / basin
        } else if ptype == PlanetType::Life && terrain.config.generation.has_continents() {
            // Keep continental shelves distinguishable from abyssal plains from orbit.
            1.0 - 0.45 * (depth / 12.0).min(1.0) - 0.55 * depth / 52.0
        } else {
            1.0 - depth / 12.0
        };
        let shallow = col.water_color.rgb().map(|v| (v * 224.0).round() as u8);
        let deep = lerp_rgb(
            [DEEP_WATER, [18, 84, 66]],
            col.water_color.fresh_weight().into(),
        );
        return lerp_rgb([deep.map(|v| v.round() as u8), shallow], blend);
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
    longitude_map(&terrain, body.size_blocks, width, height, 0)
}

/// Inverse of the shader's local normal.xy projection. The sign of the
/// spin axis selects the hemisphere, including at the exact pole.
pub fn polar_block(x: f64, y: f64, positive: bool, size: i32) -> (i32, i32) {
    let half = size / 2;
    let lon = x.atan2(y);
    let distance = (x.hypot(y).min(1.0).asin() * size as f64 / PI).floor() as i32;
    let col = (lon * size as f64 / TAU).floor() as i32;
    let row = if positive {
        half - 1 - distance
    } else {
        distance - half
    };
    ((col + half).rem_euclid(size) - half, row)
}

pub struct OrbitalMaps {
    pub surface: Vec<u8>,
    /// Two square caps side by side, negative Z first.
    pub poles: Vec<u8>,
    pub side: usize,
}

pub fn build_orbital_maps(body: &CelestialBody, width: usize, height: usize) -> OrbitalMaps {
    let size = body.size_blocks;
    let terrain = PlanetTerrain::new(body.seed, body.config, Some(size));
    // The shader switches completely to the caps before 75 degrees.
    // Skip these unused rows, leaving a margin for bilinear sampling.
    let surface = longitude_map(&terrain, size, width, height, height / 12);
    // An odd side puts the spin axis at the center of a texel. Each square
    // spans [-0.5, 0.5] on both horizontal axes of a unit sphere.
    let side = (height / 2).max(12) | 1;
    let mut poles = Vec::with_capacity(side * side * 8);
    let coord = |i: usize| (i as f64 + 0.5) / side as f64 - 0.5;
    for row in 0..side {
        for positive in [false, true] {
            for col in 0..side {
                let (x, z) = polar_block(coord(col), coord(row), positive, size);
                let rgb = sample_visible_terrain_rgb(&terrain, x, z);
                poles.extend(rgb.map(|c| c.round() as u8));
                poles.push(255);
            }
        }
    }
    OrbitalMaps {
        surface,
        poles,
        side,
    }
}

fn longitude_map(
    terrain: &PlanetTerrain,
    size: i32,
    width: usize,
    height: usize,
    skip: usize,
) -> Vec<u8> {
    let mut pixels = vec![0u8; width * height * 4];

    let size_f = size as f64;
    let half = size / 2;
    let grid_coord = |pixel: usize, count: usize| -> i32 {
        (((pixel as f64 + 0.5) / count as f64 - 0.5) * size_f).floor() as i32
    };
    let columns: Vec<i32> = (0..width).map(|c| grid_coord(c, width)).collect();

    for row in skip..height - skip {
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
            let rgb = sample_visible_terrain_rgb(terrain, x, z);
            let off = (row * width + col_i) * 4;
            pixels[off] = rgb[0].round().clamp(0.0, 255.0) as u8;
            pixels[off + 1] = rgb[1].round().clamp(0.0, 255.0) as u8;
            pixels[off + 2] = rgb[2].round().clamp(0.0, 255.0) as u8;
            pixels[off + 3] = 255;
        }
    }

    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{galaxy::Galaxy, planet_frame::surface_frame};

    #[test]
    fn polar_projection_recovers_blocks_on_both_sides_of_the_seam() {
        for size in [25_600, 153_600, 2_304_000] {
            let half = size / 2;
            for x in [-half, -half / 2, -1, 0, half / 2, half - 1] {
                for d in [0, 1, 240, size / 8] {
                    for z in [-half + d, half - 1 - d] {
                        let n =
                            surface_frame(x as f64 + 0.5, z as f64 + 0.5, size as f64, None).normal;
                        assert_eq!(polar_block(n.x, n.y, n.z > 0., size), (x, z));
                    }
                }
            }
            assert_eq!(polar_block(0., 0., false, size), (0, -half));
            assert_eq!(polar_block(0., 0., true, size), (0, half - 1));
        }
    }

    #[test]
    fn polar_texels_sample_the_same_columns_as_the_voxel_surface() {
        let galaxy = Galaxy::new(12345);
        let body = galaxy.home_system().find_body("p2").unwrap();
        let terrain = PlanetTerrain::new(body.seed, body.config, Some(body.size_blocks));
        let maps = build_orbital_maps(body, 128, 64);
        let side = maps.side;
        assert_eq!(side % 2, 1);
        assert_eq!(maps.poles.len(), side * side * 8);
        for (hemisphere, sign) in [(0, -1.), (1, 1.)] {
            for (i, j) in [(side / 2, side / 2), (5, 15), (16, 25), (28, 12)] {
                let u = (i as f64 + 0.5) / side as f64 - 0.5;
                let v = (j as f64 + 0.5) / side as f64 - 0.5;
                let n = crate::eclipse::Vec3d::new(u, v, sign * (1. - u * u - v * v).sqrt());
                let (x, z) =
                    crate::planet_frame::surface_coordinates(n, body.size_blocks as f64, None);
                let rgb = sample_visible_terrain_rgb(
                    &terrain,
                    x.floor() as i32,
                    (z.floor() as i32).min(body.size_blocks / 2 - 1),
                );
                let offset = 4 * ((2 * j + hemisphere) * side + i);
                assert_eq!(
                    &maps.poles[offset..offset + 3],
                    &rgb.map(|c| c.round() as u8)
                );
            }
        }
    }
}
