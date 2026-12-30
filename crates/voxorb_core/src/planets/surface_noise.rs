//! Surface noise in block units. The two horizontal components span the
//! equatorial plane on a cap. The third component is the signed spin axis.
use super::{smooth01, PlanetTerrain, TerrainProfile};
use crate::noise::{fbm_2d, fbm_3d, lerp};
use std::f64::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(super) struct NoisePoint {
    pub x: f64,
    pub z: f64,
    axis: Option<f64>,
}

impl NoisePoint {
    pub fn flat(x: f64, z: f64) -> Self {
        Self { x, z, axis: None }
    }

    fn spherical(x: i32, z: i32, size: i32) -> Self {
        // Match planet_frame::surface_frame at block centers. Collapse the
        // last row onto the pole so both reflected charts agree exactly.
        let radius = size as f64 / PI;
        let distance = (z + size / 2).min(size / 2 - 1 - z);
        let angle = if distance == 0 {
            0.0
        } else {
            (distance as f64 + 0.5) / radius
        };
        let (sin, cos) = angle.sin_cos();
        let (east, forward) = ((x as f64 + 0.5) * TAU / size as f64).sin_cos();
        Self {
            x: radius * sin * east,
            z: radius * sin * forward,
            axis: Some((radius * cos).copysign(z as f64)),
        }
    }

    pub fn is_flat(self) -> bool {
        self.axis.is_none()
    }

    pub fn offset(self, x: f64, z: f64) -> Self {
        Self {
            x: self.x + x,
            z: self.z + z,
            ..self
        }
    }

    pub fn scale(self, rate: f64) -> Self {
        self.stretch(rate, rate)
    }

    pub fn stretch(self, fx: f64, fz: f64) -> Self {
        Self {
            x: self.x * fx,
            z: self.z * fz,
            axis: self.axis.map(|v| v * fx),
        }
    }

    // Preserve the exact division used by the saved Continents generator.
    pub fn divide(self, width: f64) -> Self {
        Self {
            x: self.x / width,
            z: self.z / width,
            axis: self.axis.map(|v| v / width),
        }
    }

    pub fn fbm(self, seed: i32, octaves: i32) -> f64 {
        match self.axis {
            None => fbm_2d(self.x, self.z, seed, octaves),
            Some(axis) => fbm_3d(self.x, self.z, axis, seed, octaves),
        }
    }
}

impl PlanetTerrain {
    // Blend values, never coordinates. Interpolating positions would sweep
    // through thousands of noise cells at the edge of each cap.
    fn sample_surface<T>(
        &self,
        x: i32,
        z: i32,
        sample: impl Fn(NoisePoint, i32) -> T,
        blend: fn(T, T, f64) -> T,
    ) -> T {
        let flat = |x: i32| sample(NoisePoint::flat(x as f64, z as f64), self.seed);
        let Some(size) = self.surface_size else {
            return flat(x);
        };
        let latitude = (z as f64 + 0.5).abs() / self.half_size as f64;
        // Keep low latitudes (including the waterfall search) unchanged.
        // Both caps use only spherical fields from 70 degrees onward.
        let weight = if self.config.generation.has_spherical_poles() {
            smooth01((latitude - 0.64) / (70.0 / 90.0 - 0.64))
        } else {
            0.0
        };
        let cap = || sample(NoisePoint::spherical(x, z, size), self.seed);
        if weight >= 1.0 {
            return cap();
        }
        let mut value = flat(x);
        let seam = self.longitude_blend(x);
        if seam > 0.0 {
            value = blend(value, flat(x - size), seam);
        }
        if weight > 0.0 {
            value = blend(value, cap(), weight);
        }
        value
    }

    pub(super) fn sample_field(&self, x: i32, z: i32, f: impl Fn(NoisePoint, i32) -> f64) -> f64 {
        self.sample_surface(x, z, f, lerp)
    }

    pub(super) fn profile_at(&self, x: i32, z: i32) -> TerrainProfile {
        let mut profile = self.sample_surface(
            x,
            z,
            |p, _| self.terrain_profile(p),
            |a, b, t| TerrainProfile {
                height: lerp(a.height, b.height, t),
                continent: lerp(a.continent, b.continent, t),
                lake_cut: lerp(a.lake_cut, b.lake_cut, t),
                river_cut: lerp(a.river_cut, b.river_cut, t),
            },
        );
        // Deepen only after chart blending. Otherwise a deep sea in one chart
        // can pull dry land below sea level in the other at a seam or polar cap.
        if self.config.generation.has_deep_oceans() {
            self.deepen_ocean(x, z, &mut profile);
        }
        profile
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::Galaxy;

    #[test]
    fn near_each_pole_noise_tracks_physical_distance_even_across_longitude_wrap() {
        let galaxy = Galaxy::new(12345);
        let body = galaxy.home_system().find_body("p2").unwrap();
        let size = body.size_blocks;
        let terrain = PlanetTerrain::new(body.seed, body.config, Some(size));
        let half = size / 2;
        for z in [-half + 600, half - 601] {
            // 40 chart columns span about one block on this parallel.
            // Compare chord length in the actual noise domain with the
            // distance along a meridian, including the wrap at +/-180°.
            let xyz = |x, z| {
                terrain.sample_surface(x, z, |p, _| p, |_, _, _| panic!("flat sample in cap"))
            };
            let distance = |a: NoisePoint, b: NoisePoint| {
                (a.x - b.x)
                    .hypot(a.z - b.z)
                    .hypot(a.axis.unwrap() - b.axis.unwrap())
            };
            let center = xyz(half - 20, z);
            let east = distance(center, xyz(-half + 20, z));
            let south = distance(center, xyz(half - 20, z + 1));
            assert!((east / south - 1.).abs() < 0.02);
            assert!((south - 1.).abs() < 1e-6);
        }
    }
}
