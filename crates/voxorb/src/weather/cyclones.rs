//! Survey open ocean once per surface. A track is a function of the body seed
//! and astronomical time, so loading a save and scrubbing a forecast agree.
use super::WeatherMode;
mod tropical;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
pub use tropical::{Stage, Tropical};
use voxorb_core::{
    galaxy::CelestialBody,
    noise::hash3,
    planets::{ClimateZone, PlanetTerrain, PlanetType, WaterBody},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Tropical,
    Temperate,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Tropical => "热带气旋",
            Self::Temperate => "温带气旋",
        }
    }
}

// One independent storm track per hemisphere and latitude belt.
pub const COUNT: usize = 4;

#[derive(Default)]
pub struct Basins {
    tracks: [Vec<Track>; COUNT],
}

struct Track {
    origin: Vec2,
    drift: Vec2,
    turn: f32,
    landfall: f32,
}

impl Track {
    fn position(&self, age: f32) -> Vec2 {
        let recurve = ((age - 0.45) / 0.55).max(0.).powi(2);
        self.origin
            + self.drift * age
            + Vec2::new(1., self.origin.y.signum() * 0.35) * self.turn * recurve
    }
}

fn block_at(pos: Vec2, size: f32) -> IVec2 {
    (pos * Vec2::new(size / TAU, size / PI)).floor().as_ivec2()
}

fn open_ocean(terrain: &PlanetTerrain, origin: Vec2, size: f32, zone: ClimateZone) -> bool {
    let p = block_at(origin, size);
    let col = terrain.column_at(p.x, p.y);
    if col.water_body() != Some(WaterBody::Marine)
        || col.climate != zone
        || col.has_ice_cap
        || col.under_water_depth < 8
    {
        return false;
    }
    // Two staggered rings in physical distance. One east-west map block
    // spans twice the meridional distance at the equator.
    let scale = Vec2::new(0.5 / origin.y.cos(), 1.);
    for (radius, offset) in [(384., 0.), (768., 0.5)] {
        let mut wet = 0;
        for i in 0..8 {
            let d = Vec2::from_angle((i as f32 + offset) * TAU / 8.);
            let q = p + (d * scale * radius).round().as_ivec2();
            let c = terrain.column_at(q.x, q.y);
            if c.water_body() == Some(WaterBody::Marine)
                && !c.has_ice_cap
                && c.under_water_depth >= 4
            {
                wet += 1;
            }
        }
        if wet < 6 {
            return false;
        }
    }
    true
}

impl Basins {
    pub fn survey(terrain: &PlanetTerrain) -> Self {
        let mut basins = Self::default();
        let Some(size) = terrain.surface_size else {
            return basins;
        };
        if !matches!(
            terrain.config.planet_type,
            PlanetType::Life | PlanetType::Ocean
        ) {
            return basins;
        }
        let size = size as f32;
        for (slot, tracks) in basins.tracks.iter_mut().enumerate() {
            let sign = if slot % 2 == 0 { -1. } else { 1. };
            let tropical = slot < 2;
            let zone = if tropical {
                ClimateZone::Tropical
            } else {
                ClimateZone::Temperate
            };
            for sector in 0..16 {
                for attempt in 0..6 {
                    let draw = |i| {
                        hash3(
                            slot as i32,
                            sector,
                            attempt * 4 + i,
                            terrain.seed ^ 0x473b_12fd,
                        ) as f32
                    };
                    let lon = (sector as f32 + draw(0)) * (TAU / 16.) - PI;
                    // Stay away from the equator where Coriolis forcing vanishes.
                    let lat = if tropical {
                        7. + 16. * draw(1)
                    } else {
                        33. + 18. * draw(1)
                    };
                    let origin = Vec2::new(lon, sign * lat.to_radians());
                    if !open_ocean(terrain, origin, size, zone) {
                        continue;
                    }
                    let east = if tropical {
                        -0.34 - 0.3 * draw(2)
                    } else {
                        0.72 + 0.52 * draw(2)
                    };
                    let drift = Vec2::new(east, sign * (0.09 + 0.14 * draw(3)));
                    let mut track = Track {
                        origin,
                        drift,
                        turn: if tropical {
                            0.34 * hash3(slot as i32, sector, 29, terrain.seed) as f32
                        } else {
                            0.
                        },
                        landfall: 1.,
                    };
                    // A short island crossing does not shut down the warm core.
                    if tropical {
                        let mut inland = false;
                        for step in 1..=10 {
                            let age = step as f32 * 0.1;
                            let p = block_at(track.position(age), size);
                            let dry =
                                terrain.column_at(p.x, p.y).water_body() != Some(WaterBody::Marine);
                            if dry && inland {
                                track.landfall = age - 0.1;
                                break;
                            }
                            inland = dry;
                        }
                    }
                    tracks.push(track);
                    break;
                }
            }
        }
        basins
    }

    pub fn at(&self, body: &CelestialBody, time: f64, mode: WeatherMode) -> Cyclones {
        let air = body.config.atmosphere;
        if mode != WeatherMode::Auto
            || !air.has_atmosphere
            || !air.has_clouds
            || air.cloud_cover <= 0.
        {
            return default();
        }
        std::array::from_fn(|i| {
            let tracks = &self.tracks[i];
            if tracks.is_empty() {
                return default();
            }
            let draw = |cycle, ch| hash3(i as i32, cycle, ch, body.seed ^ 0x64ad_05e7);
            let tropical = i < 2;
            let period = if tropical { 435. } else { 315. } + 90. * draw(0, 0);
            let t = time / period + draw(0, 1);
            let cycle = t.floor() as i32;
            let mut age = t.rem_euclid(1.) as f32;
            let index = (draw(cycle, 2) * tracks.len() as f64) as usize;
            let track = &tracks[index];
            if tropical {
                age /= 0.74 + 0.25 * draw(cycle, 5) as f32;
                if age >= 1. || age >= track.landfall + 0.35 {
                    return default();
                }
            }
            let pos = track.position(age);
            let (sl, cl) = pos.x.sin_cos();
            let (sb, cb) = pos.y.sin_cos();
            let mut storm = Cyclone {
                center: Vec3::new(sl * cb, cl * cb, sb),
                radius: 0.31 * (0.82 + 0.34 * draw(cycle, 3) as f32),
                strength: smooth(age, 0., 0.24) * (1. - smooth(age, 0.68, 1.)),
                phase: TAU * (draw(cycle, 4) as f32 + 3. * age),
                kind: Kind::Temperate,
                structure: default(),
            };
            if tropical {
                let profile = Tropical::evolve(age, track.landfall, |ch| draw(cycle, ch) as f32);
                storm.kind = Kind::Tropical;
                storm.radius = (0.17 + 0.16 * draw(cycle, 3) as f32)
                    * (0.52 + 0.48 * smooth(age, 0., 0.48) + 0.14 * smooth(age, 0.52, 0.92));
                // Residual cloud and rain outlive the organised wind field.
                storm.strength = smooth(age, 0., 0.12)
                    * (0.38 + 0.62 * smooth(profile.intensity, 0.08, 0.86))
                    * (1. - smooth(age, 0.84, 1.))
                    * (1. - smooth(age - track.landfall, 0.22, 0.35));
                storm.phase =
                    TAU * (draw(cycle, 4) as f32 + 0.45 * age + 1.15 * smooth(age, 0.12, 0.96));
                storm.structure = profile;
            }
            storm
        })
    }
}

pub type Cyclones = [Cyclone; COUNT];

#[derive(Clone, Copy, Debug, Default)]
pub struct Cyclone {
    pub center: Vec3,
    pub radius: f32,
    pub strength: f32,
    pub phase: f32,
    pub kind: Kind,
    pub structure: Tropical,
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Influence {
    pub kind: Kind,
    pub weight: f32,
    /// Fraction of the blended storm field contributed by tropical systems.
    pub tropical_share: f32,
    pub rain: f32,
    pub wind: Vec2,
    pub eye: bool,
    pub stage: Option<Stage>,
}

impl Influence {
    pub fn active(self) -> bool {
        self.weight > 0.26
    }
}

fn smooth(x: f32, lo: f32, hi: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn east(n: Vec3) -> Vec3 {
    Vec3::new(n.y, -n.x, 0.).normalize_or_zero()
}

// Mirror the rain bands in clouds.wgsl. Coordinates are east and south
// in the storm's tangent plane, continuous across the longitude seam.
pub fn influence(storms: &Cyclones, n: Vec3) -> Influence {
    let mut result = Influence::default();
    // Blend overlapping systems from the outer fronts to tropical cores.
    // A closed eye must displace background rain even on a frontal boundary.
    for storm in storms.iter().rev() {
        let delta = n - storm.center;
        if storm.strength <= 0. || delta.length_squared() >= storm.radius * storm.radius {
            continue;
        }
        let r = delta.length() / storm.radius;
        let weight = storm.strength * (1. - smooth(r, 0.64, 1.));
        if weight <= 0. {
            continue;
        }
        let axis = east(storm.center);
        let x = delta.dot(axis);
        let y = delta.dot(axis.cross(storm.center));
        let sign = storm.center.z.signum();
        let a = y.atan2(x) * sign;
        let tropical = storm.kind == Kind::Tropical;
        let (rain, speed, eye) = if tropical {
            storm.structure.sample(r, a, storm.phase)
        } else {
            // A broad comma head trails into a narrow, equatorward cold front.
            let front = smooth(
                (a + 3.8 * r - 1.35 - 0.20 * storm.phase.sin()).cos(),
                0.40,
                0.97,
            );
            let head = 1. - smooth(r, 0.13, 0.55);
            (
                0.12 + 0.83 * head.max(front),
                21. * smooth(r, 0., 0.28) * (0.72 + 0.28 * front),
                false,
            )
        };
        let radial = (n * n.dot(storm.center) - storm.center).normalize_or_zero();
        let flow = (radial.cross(n) * sign - radial * 0.19) * speed;
        let e = east(n);
        let current = Influence {
            kind: storm.kind,
            weight,
            tropical_share: if tropical { 1. } else { 0. },
            rain,
            wind: Vec2::new(flow.dot(e), flow.dot(e.cross(n))),
            eye,
            stage: tropical.then_some(storm.structure.stage),
        };
        let total = weight + (1. - weight) * result.weight;
        let share = weight / total;
        result = Influence {
            weight: total,
            tropical_share: result.tropical_share.lerp(current.tropical_share, share),
            wind: result.wind.lerp(current.wind, share),
            rain: result.rain.lerp(current.rain, share),
            ..if share >= 0.5 { current } else { result }
        };
    }
    if !result.active() {
        result.stage = None;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::{conditions_at, Sky};
    use voxorb_core::galaxy::Galaxy;

    #[test]
    fn genesis_requires_open_sea_in_the_right_climate() {
        let galaxy = Galaxy::new(12345);
        for body in &galaxy.home_system().planets {
            let t = PlanetTerrain::new(body.seed, body.config, Some(body.size_blocks));
            let basins = Basins::survey(&t);
            let ocean_world = matches!(
                body.config.planet_type,
                PlanetType::Life | PlanetType::Ocean
            );
            for (i, tracks) in basins.tracks.iter().enumerate() {
                assert_eq!(!tracks.is_empty(), ocean_world, "{} {i}", body.name);
                for track in tracks {
                    let p = block_at(track.origin, body.size_blocks as f32);
                    let c = t.column_at(p.x, p.y);
                    assert_eq!(c.water_body(), Some(WaterBody::Marine));
                    assert_eq!(
                        c.climate,
                        if i < 2 {
                            ClimateZone::Tropical
                        } else {
                            ClimateZone::Temperate
                        }
                    );
                    assert!(c.under_water_depth >= 8 && !c.has_ice_cap);
                }
            }
            if body.config.planet_type == PlanetType::Life {
                let size = body.size_blocks as f32;
                for (x, z) in [(8., 8.), (192., 0.)] {
                    assert!(!open_ocean(
                        &t,
                        Vec2::new(x * TAU, z * PI) / size,
                        size,
                        ClimateZone::Tropical
                    ));
                }
            }
        }
    }

    #[test]
    fn ocean_climate_is_usually_wet_and_often_torrential() {
        let g = Galaxy::new(12345);
        let b = g.home_system().find_body("p3").unwrap();
        let t = PlanetTerrain::new(b.seed, b.config, Some(b.size_blocks));
        let basins = Basins::survey(&t);
        let (mut wet, mut heavy, mut overcast) = (0, 0, 0);
        for i in 0..10_000 {
            let time = i as f64;
            let storms = basins.at(b, time, WeatherMode::Auto);
            let c = conditions_at(b, time, Vec3::Y, WeatherMode::Auto, &storms, || false);
            wet += usize::from(c.sky().wet());
            heavy += usize::from(c.precipitation >= 0.8);
            overcast += usize::from(c.overcast >= 0.5);
            assert!((0.0..=1.).contains(&c.precipitation));
        }
        println!("远潮 10000 samples: rain {wet}, heavy {heavy}, overcast {overcast}");
        assert!((6000..9000).contains(&wet) && heavy > 4500 && overcast > 7500);
        for mode in [WeatherMode::Clear, WeatherMode::Snow] {
            assert!(basins.at(b, 50., mode).iter().all(|c| c.strength == 0.));
        }
    }

    #[test]
    fn eye_eyewall_hemispheres_and_frontal_rain_are_distinct() {
        for sign in [-1., 1.] {
            // A meridian crossing through the eye exercises longitude wrap.
            let center = Vec3::new(0., -1., 0.3 * sign).normalize();
            let mut storms = Cyclones::default();
            storms[0] = Cyclone {
                center,
                radius: 0.22,
                strength: 1.,
                structure: Tropical::evolve(0.5, 1., |ch| if ch == 6 { 0.94 } else { 0.6 }),
                ..default()
            };
            let eye = influence(&storms, center);
            assert!(eye.eye && eye.wind.length() < 0.01 && eye.rain == 0.);
            let offset = |r: f32| (center + east(center) * r).normalize();
            let distance = storms[0].structure.wind_radius * storms[0].radius;
            let wall = influence(&storms, offset(distance));
            assert!(wall.wind.y * sign > 28. && wall.rain > 0.95);
            assert!(influence(&storms, offset(-distance)).wind.y * sign < -28.);
            assert_eq!(influence(&storms, offset(0.4)).weight, 0.);
            storms[0].kind = Kind::Temperate;
            let core = influence(&storms, center);
            assert!(!core.eye && core.rain > 0.9);
            let a = influence(&storms, offset(0.12));
            let b = influence(&storms, offset(-0.12));
            assert!((a.rain - b.rain).abs() > 0.3);
        }
    }

    #[test]
    fn tropical_lifecycle_replays_through_dissipation() {
        use Stage::*;
        let g = Galaxy::new(12345);
        let b = g.home_system().find_body("p3").unwrap();
        let basins = Basins::survey(&PlanetTerrain::new(b.seed, b.config, Some(b.size_blocks)));
        // Same southern storm as the satellite rendering test. Seek out of
        // order so the forecast cannot rely on a previous simulation frame.
        for (time, expected) in [
            (3177, Replacement),
            (2978, Disturbance),
            (3012, Depression),
            (3038, Storm),
            (3090, Intensifying),
            (3153, Mature),
            (3215, Mature),
            (3270, Weakening),
            (3330, Remnant),
        ] {
            let storms = basins.at(b, time as f64, WeatherMode::Auto);
            let storm = storms[1];
            assert_eq!(storm.structure.stage, expected);
            let c = conditions_at(
                b,
                time as f64,
                storm.center,
                WeatherMode::Auto,
                &storms,
                || false,
            );
            assert_eq!(c.regime.cyclone.stage, Some(expected), "time {time}");
        }
        let mut previous = 1.;
        for time in 3330..3500 {
            let storm = basins.at(b, time as f64, WeatherMode::Auto)[1];
            assert!(storm.strength <= previous);
            if storm.strength == 0. {
                assert!(previous < 0.01);
                return;
            }
            previous = storm.strength;
        }
        panic!("remnant never dissipated");
    }

    #[test]
    fn eyewall_replacement_moves_the_outer_wind_and_rain_maximum_inwards() {
        let g = Galaxy::new(12345);
        let b = g.home_system().find_body("p3").unwrap();
        let basins = Basins::survey(&PlanetTerrain::new(b.seed, b.config, Some(b.size_blocks)));
        let at = |t| basins.at(b, t, WeatherMode::Auto)[1].structure;
        let (before, dual, merging, after) = (at(3153.), at(3177.), at(3191.), at(3215.));
        assert!(dual.intensity < before.intensity && dual.intensity < after.intensity);
        assert!(dual.opening < before.opening && after.opening > dual.opening);
        assert!(after.eye_radius > before.eye_radius * 1.4);
        assert!(
            dual.outer_radius > merging.outer_radius && merging.outer_radius > after.wind_radius
        );
        assert_eq!(after.replacement, 0.);
        let sample = |r| dual.sample(r, 0., 0.);
        let (rain, wind, _) = sample(0.5 * (dual.wind_radius + dual.outer_radius));
        for r in [dual.wind_radius, dual.outer_radius] {
            let (peak_rain, peak_wind, _) = sample(r);
            assert!(peak_rain > rain && peak_wind > wind);
        }
    }

    #[test]
    fn landfall_cuts_off_growth_even_before_peak_intensity() {
        for landfall in [0.1, 0.25, 0.42, 0.45, 0.54] {
            let at = |age| Tropical::evolve(age, landfall, |_| 0.1);
            let mut prev = at(landfall);
            assert_eq!(prev.stage, Stage::Weakening);
            for step in 1..=30 {
                let next = at(landfall + step as f32 * 0.01);
                assert!(next.intensity <= prev.intensity && next.opening <= prev.opening);
                prev = next;
            }
            assert_eq!(prev.stage, Stage::Remnant);
            assert_eq!(prev.opening, 0.);
        }
    }

    #[test]
    fn shear_and_structure_vary_between_storms() {
        let at = |family, age| Tropical::evolve(age, 1., |ch| if ch == 6 { family } else { 0.5 });
        let small = at(0.05, 0.5);
        let annular = at(0.25, 0.5);
        let banded = at(0.4, 0.5);
        let broad = at(0.55, 0.5);
        let overcast = at(0.95, 0.5);
        assert!(small.opening > 0.9 && annular.eye_radius > 3. * small.eye_radius);
        assert!(banded.bands > 3. * annular.bands && broad.shield > banded.shield);
        assert!(overcast.shield > broad.shield && overcast.eye_radius < broad.eye_radius);
        for step in 0..=100 {
            let sheared = at(0.75, step as f32 / 100.);
            assert_eq!(sheared.opening, 0.);
            assert_eq!(sheared.replacement, 0.);
            assert!(sheared.shear > broad.shear);
        }
    }

    #[test]
    fn crossing_a_front_changes_cloud_depth_and_rain_continuously() {
        let center = Vec3::new(0., 1., -0.3).normalize();
        let mut storms = Cyclones::default();
        storms[0] = Cyclone {
            center,
            radius: 0.23,
            strength: 1.,
            structure: Tropical::evolve(0.5, 1., |ch| if ch == 6 { 0.95 } else { 0.5 }),
            ..default()
        };
        storms[2] = Cyclone {
            center,
            radius: 0.4,
            strength: 1.,
            kind: Kind::Temperate,
            ..default()
        };
        let eye = influence(&storms, center);
        assert!(eye.eye && eye.rain == 0. && eye.wind.length() < 0.01);
        let regime = crate::weather::Regime {
            enabled: true,
            ..default()
        };
        let sample = |r: f32| {
            let n = (center + east(center) * r).normalize();
            regime.with_cyclones(&storms, n)
        };
        let mut prev = sample(0.15);
        assert_eq!(prev.cyclone.kind, Kind::Tropical);
        for i in 1..=1000 {
            let next = sample(0.15 + i as f32 * 0.0001);
            assert!(next.deck().distance(prev.deck()) < 0.5);
            assert!((next.cyclone.rain - prev.cyclone.rain).abs() < 0.02);
            prev = next;
        }
        assert_eq!(prev.cyclone.kind, Kind::Temperate);
    }

    #[test]
    fn storm_tracks_move_and_replay_from_the_same_seed() {
        let g = Galaxy::new(12345);
        let body = g.home_system().find_body("p2").unwrap();
        let t = PlanetTerrain::new(body.seed, body.config, Some(body.size_blocks));
        let a = Basins::survey(&t);
        let b = Basins::survey(&t);
        let mut seen = [false; COUNT];
        for second in (0..6000).step_by(20) {
            let time = second as f64;
            let mode = WeatherMode::Auto;
            let storms = a.at(body, time, mode);
            let next = a.at(body, time + 1., mode);
            let replay = b.at(body, time, mode);
            for (i, storm) in storms.iter().enumerate() {
                assert_eq!(storm.center, replay[i].center);
                if storm.strength < 0.95 {
                    continue;
                }
                assert_ne!(storm.center, next[i].center);
                let normal = (storm.center
                    + east(storm.center) * storm.radius * storm.structure.wind_radius)
                    .normalize();
                let c = conditions_at(body, time, normal, mode, &storms, || false);
                seen[i] |= c.sky()
                    == if i < 2 {
                        Sky::TropicalCyclone
                    } else {
                        Sky::TemperateCyclone
                    };
            }
        }
        assert!(seen.into_iter().all(|x| x));
    }
}
