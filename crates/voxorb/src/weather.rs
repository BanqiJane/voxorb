//! Deterministic local weather. The surface, cloud shadows and orbital view
//! use the same body-fixed coordinates and the saved astronomical clock.
use crate::state::{GameSession, SceneMode};
use bevy::prelude::*;
use voxorb_core::{
    galaxy::CelestialBody,
    noise::hash3,
    planet_frame::{smooth_band, surface_frame},
    planets::{ClimateZone, ColumnSample, PlanetType},
    terrain_common::CHUNK,
    world::ChunkKey,
};

pub mod cyclones;
pub mod forecast;
pub mod maps;
mod particles;
mod rain_map;
pub(crate) use rain_map::{sync_rain_map, RainMap};

const VISIBLE_PRECIPITATION: f32 = 0.015;

pub struct WeatherPlugin;
impl Plugin for WeatherPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::load_internal_asset!(
            app,
            particles::SHADER,
            "shaders/precipitation.wgsl",
            Shader::from_wgsl
        );
        app.init_resource::<RainMap>()
            .add_plugins(maps::MapPlugin)
            .add_plugins(MaterialPlugin::<particles::PrecipitationMaterial>::default())
            .add_systems(Startup, particles::setup)
            .add_systems(
                Update,
                (
                    update_weather
                        .before(crate::voxel_render::sync_camera_and_lighting)
                        .before(crate::clouds::OrbitViewSync),
                    sync_rain_map
                        .after(crate::voxel_render::sync_camera_and_lighting)
                        .after(crate::voxel_render::stream_and_mesh_chunks),
                    particles::render.after(sync_rain_map),
                )
                    .in_set(crate::SceneSync),
            );
    }
}

// The numeric values are shared with clouds.wgsl.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum CloudKind {
    Cirrus,
    Cirrocumulus,
    Cirrostratus,
    Altocumulus,
    Altostratus,
    Nimbostratus,
    Stratus,
    Stratocumulus,
    #[default]
    Cumulus,
    Cumulonimbus,
}

use CloudKind::*;

impl CloudKind {
    pub const ALL: [Self; 10] = [
        Cirrus,
        Cirrocumulus,
        Cirrostratus,
        Altocumulus,
        Altostratus,
        Nimbostratus,
        Stratus,
        Stratocumulus,
        Cumulus,
        Cumulonimbus,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Cirrus => "卷云",
            Cirrocumulus => "卷积云",
            Cirrostratus => "卷层云",
            Altocumulus => "高积云",
            Altostratus => "高层云",
            Nimbostratus => "雨层云",
            Stratus => "层云",
            Stratocumulus => "层积云",
            Cumulus => "积云",
            Cumulonimbus => "积雨云",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Cirrus => "高云 · 风吹开的纤细羽丝",
            Cirrocumulus => "高云 · 鱼鳞般的白色小云片",
            Cirrostratus => "高云 · 薄纱透光，日晕可见",
            Altocumulus => "中云 · 成群的圆形云块",
            Altostratus => "中云 · 灰蓝云幕，日光朦胧",
            Nimbostratus => "中低云 · 厚重云幕，持续雨雪",
            Stratus => "低云 · 近地云雾",
            Stratocumulus => "低云 · 起伏相连的云卷",
            Cumulus => "低云 · 平底、棉絮状云顶",
            Cumulonimbus => "垂直发展云 · 砧状云顶，雷阵雨",
        }
    }

    // Cloud base, vertical depth and relative extinction. Heights are
    // compressed into the playable atmosphere, below the orbital handoff.
    fn deck(self) -> Vec3 {
        match self {
            Cirrus => Vec3::new(266., 18., 0.42),
            Cirrocumulus => Vec3::new(248., 20., 0.66),
            Cirrostratus => Vec3::new(239., 23., 0.36),
            Altocumulus => Vec3::new(206., 33., 0.82),
            Altostratus => Vec3::new(196., 41., 0.75),
            Nimbostratus => Vec3::new(159., 65., 1.10),
            Stratus => Vec3::new(130., 25., 1.05),
            Stratocumulus => Vec3::new(153., 33., 0.95),
            Cumulus => Vec3::new(174., 42., 1.0),
            Cumulonimbus => Vec3::new(156., 136., 0.93),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeatherMode {
    #[default]
    Auto,
    Clear,
    Cloud(CloudKind),
    Snow,
}

impl WeatherMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动天气",
            Self::Clear => "晴空",
            Self::Snow => "降雪",
            Self::Cloud(c) => c.name(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Regime {
    pub enabled: bool,
    pub forced: bool,
    pub phases: Vec2,
    pub moisture: f32,
    pub from: CloudKind,
    pub to: CloudKind,
    pub blend: f32,
    pub maritime: bool,
    pub cyclone: cyclones::Influence,
}

impl Regime {
    pub fn at(body: &CelestialBody, time: f64, normal: Vec3, mode: WeatherMode) -> Self {
        let air = body.config.atmosphere;
        if !air.has_atmosphere
            || !air.has_clouds
            || air.cloud_cover <= 0.
            || mode == WeatherMode::Clear
        {
            return Self::default();
        }
        if mode != WeatherMode::Auto {
            let kind = if let WeatherMode::Cloud(k) = mode {
                k
            } else {
                Nimbostratus
            };
            return Self {
                enabled: true,
                forced: true,
                moisture: 1.,
                from: kind,
                to: kind,
                ..default()
            };
        }

        let phase = |i, period: f64| {
            let cycles = time / period + hash3(i, 21, 4, body.seed);
            (cycles.rem_euclid(1.) * std::f64::consts::TAU) as f32
        };
        let phases = Vec2::new(phase(3, 390.), phase(4, 877.));
        let n = Self::wind(body, time) * normal;
        // Keep in sync with the regional moisture function in clouds.wgsl.
        let bend = (n.dot(Vec3::new(2.3, 1., -3.)) + phases.y).sin();
        let humidity = (n.dot(Vec3::new(4.4, -1.24, -4.8)) + 0.58 * bend + phases.x).cos();
        let maritime = body.config.planet_type == PlanetType::Ocean;
        let moisture = if maritime {
            smooth_band(humidity as f64, -0.998, -0.78)
        } else {
            smooth_band(humidity as f64, -0.72, 0.12)
        } as f32;

        // Stratiform frontal passage and convective growth have distinct
        // progressions. The dry fronts above travel at a different rate.
        const PATH: [CloudKind; 12] = [
            Cirrus,
            Cirrostratus,
            Altostratus,
            Nimbostratus,
            Stratus,
            Stratocumulus,
            Cumulus,
            Altocumulus,
            Cirrocumulus,
            Cumulus,
            Cumulonimbus,
            Stratocumulus,
        ];
        // Long rain shields interrupted by convective bursts and short breaks.
        const OCEAN: [CloudKind; 12] = [
            Nimbostratus,
            Cumulonimbus,
            Nimbostratus,
            Stratus,
            Nimbostratus,
            Cumulonimbus,
            Cumulonimbus,
            Stratocumulus,
            Nimbostratus,
            Cumulonimbus,
            Nimbostratus,
            Altostratus,
        ];
        let path = if maritime { &OCEAN } else { &PATH };
        // Vary the speed independently of the 390 s dry front. In particular,
        // a full cycle near 780 s could hide the same genus for many days.
        let period = 44. + 9. * hash3(7, 21, 4, body.seed);
        let cycle = (time / period
            + 0.46 * (time / 91.).sin()
            + hash3(4, 21, 4, body.seed) * PATH.len() as f64
            + 0.17
            + n.dot(Vec3::new(2.7, 0., -3.2)) as f64)
            .rem_euclid(PATH.len() as f64);
        let i = cycle.floor() as usize;
        Self {
            enabled: true,
            forced: false,
            phases,
            moisture,
            from: path[i],
            to: path[(i + 1) % path.len()],
            blend: smooth_band(cycle.fract(), 0.70, 1.) as f32,
            maritime,
            cyclone: default(),
        }
    }

    pub fn with_cyclones(mut self, storms: &cyclones::Cyclones, normal: Vec3) -> Self {
        if self.enabled && !self.forced {
            self.cyclone = cyclones::influence(storms, normal);
            let c = self.cyclone;
            self.moisture = self.moisture.lerp((1.7 * c.rain).min(1.), c.weight);
        }
        self
    }

    fn storm_cloud(self) -> CloudKind {
        if self.cyclone.kind == cyclones::Kind::Tropical {
            Cumulonimbus
        } else {
            Nimbostratus
        }
    }

    pub fn wind(body: &CelestialBody, time: f64) -> Mat3 {
        let radius = body.size_blocks as f64 / std::f64::consts::PI;
        Mat3::from_rotation_z((-time * 0.92 / radius).rem_euclid(std::f64::consts::TAU) as f32)
    }

    pub fn deck(self) -> Vec3 {
        let storm = Nimbostratus
            .deck()
            .lerp(Cumulonimbus.deck(), self.cyclone.tropical_share);
        self.from
            .deck()
            .lerp(self.to.deck(), self.blend)
            .lerp(storm, self.cyclone.weight)
    }

    pub fn dominant(self) -> CloudKind {
        if self.cyclone.active() {
            self.storm_cloud()
        } else if self.blend < 0.5 {
            self.from
        } else {
            self.to
        }
    }

    fn weight(self, kind: CloudKind) -> f32 {
        let a = if self.from == kind {
            1. - self.blend
        } else {
            0.
        };
        a + if self.to == kind { self.blend } else { 0. }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Conditions {
    pub regime: Regime,
    pub precipitation: f32,
    pub snow: bool,
    pub storm: f32,
    pub fog: f32,
    pub overcast: f32,
    pub flash: f32,
    pub wind: Vec2,
    /// Local airflow from the prevailing breeze and ordinary storms alone.
    pub background_wind: Vec2,
    pub strike: i32,
}

// In the same order as the symbols on the weather instrument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Clear,
    Fair,
    Cloudy,
    Overcast,
    Fog,
    Rain,
    Storm,
    Snow,
    Downpour,
    TropicalCyclone,
    TemperateCyclone,
}

impl Sky {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => "晴空",
            Self::Fair => "少云",
            Self::Cloudy => "多云",
            Self::Overcast => "阴天",
            Self::Fog => "雾",
            Self::Rain => "持续降雨",
            Self::Storm => "雷阵雨",
            Self::Snow => "降雪",
            Self::Downpour => "暴雨",
            Self::TropicalCyclone => "热带气旋",
            Self::TemperateCyclone => "温带气旋",
        }
    }

    pub fn wet(self) -> bool {
        matches!(
            self,
            Self::Rain
                | Self::Storm
                | Self::Snow
                | Self::Downpour
                | Self::TropicalCyclone
                | Self::TemperateCyclone
        )
    }
}

impl Conditions {
    fn precipitation_ceiling(self) -> f32 {
        self.regime.deck().x + 4.
    }

    /// Extra rain curtains and haze in ocean squalls and cyclone rain bands.
    pub fn downpour(self) -> f32 {
        if self.snow {
            return 0.;
        }
        let exposure = if self.regime.maritime {
            1.
        } else {
            self.regime.cyclone.weight
        };
        exposure * smooth_band(self.precipitation as f64, 0.55, 0.95) as f32
    }

    pub fn label(self) -> &'static str {
        if self.regime.cyclone.eye {
            "气旋风眼"
        } else {
            self.sky().label()
        }
    }

    pub fn sky(self) -> Sky {
        if !self.regime.enabled || self.regime.moisture < 0.025 {
            return Sky::Clear;
        }
        if self.precipitation > 0.04 {
            if self.regime.cyclone.active() {
                return match self.regime.cyclone.kind {
                    cyclones::Kind::Tropical => Sky::TropicalCyclone,
                    cyclones::Kind::Temperate => Sky::TemperateCyclone,
                };
            }
            if self.snow {
                return Sky::Snow;
            }
            if self.regime.maritime && self.precipitation >= 0.80 {
                return Sky::Downpour;
            }
            if self.storm > 0.2 {
                return Sky::Storm;
            }
            return Sky::Rain;
        }
        if self.fog > 0.4 {
            return Sky::Fog;
        }
        if self.overcast > 0.36 {
            return Sky::Overcast;
        }
        if self.regime.moisture < 0.55 {
            return Sky::Fair;
        }
        Sky::Cloudy
    }

    pub fn at(regime: Regime, time: f64, seed: i32, snow: bool, arid: bool) -> Self {
        let wet = smooth_band(regime.moisture as f64, 0.33, 0.92) as f32;
        let c = regime.cyclone;
        let background = wet * (1. - c.weight);
        let thunder = regime.weight(Cumulonimbus) * background;
        let steady = regime.weight(Nimbostratus) * background;
        let fog = regime.weight(Stratus) * background;
        let overcast = (thunder
            + steady
            + 0.75 * fog
            + 0.54 * regime.weight(Altostratus) * background
            + c.weight * (1.7 * c.rain).min(1.))
        .min(1.);
        let steady_rate = if regime.maritime { 0.91 } else { 0.72 };
        let rain = thunder + steady_rate * steady;
        let humidity = if arid && !regime.forced { 0.12 } else { 1. };
        let precipitation = (rain * humidity + c.weight * c.rain).min(1.);
        let convection = 0.35 + 0.65 * c.tropical_share;
        let storm = thunder + c.weight * c.rain * convection;
        let wave = |speed: f64| (time * speed + hash3(8, 4, 1, seed) * 6.).sin() as f32;
        let background_wind = Vec2::new(-1., 0.46 * wave(0.31))
            * ((1.7 + 0.6 * wave(0.63)) * (1. - c.weight)
                + thunder * (5. + 2.5 * wave(1.8))
                + if regime.maritime {
                    4. * (thunder + steady)
                } else {
                    0.
                });
        let wind = background_wind + c.wind * c.weight * (1. + 0.12 * wave(1.8));
        // A single, short flash per strike with irregular spacing.
        let strike = (time / 11.).floor() as i32;
        let age = time.rem_euclid(11.) - 1. - hash3(strike, 33, 8, seed) * 8.;
        let flash = if (0.0..0.42).contains(&age) && !snow {
            storm * (1. - smooth_band(age, 0.05, 0.42) as f32)
        } else {
            0.
        };
        Self {
            regime,
            precipitation,
            snow,
            storm,
            fog,
            overcast,
            flash,
            wind,
            background_wind,
            strike,
        }
    }

    // Rain haze and reduced sunlight belong below the cloud, not above it.
    pub fn below(self, y: f32) -> f32 {
        let deck = self.regime.deck();
        1. - smooth_band(y as f64, deck.x as f64, (deck.x + deck.y) as f64) as f32
    }
}

fn update_weather(mut s: ResMut<GameSession>) {
    s.weather = local_conditions(&s);
}

pub(crate) fn local_conditions(s: &GameSession) -> Conditions {
    LocalWeather::new(s).at(s.simulation_seconds)
}

/// Apply local precipitation around the player every quarter second.
pub(crate) fn apply_precipitation(s: &mut GameSession, center: ChunkKey, batch: u64) {
    let weather = local_conditions(s);
    if weather.precipitation < VISIBLE_PRECIPITATION {
        return;
    }
    if !weather.snow {
        let ceiling = weather.precipitation_ceiling();
        for dz in -1..=1 {
            for dx in -1..=1 {
                let key = s.world.chunk_key(center.0 + dx, center.1 + dz);
                s.world.harden_cement_in_rain(key, ceiling);
            }
        }
        return;
    }
    // Only snow needs to sample whole chunks. Stagger those edits across frames.
    if weather.precipitation <= 0.04 {
        return;
    }
    let slot = ((batch + 4) % 9) as i32;
    let x0 = (center.0 + slot % 3 - 1) * CHUNK;
    let z0 = (center.1 + slot / 3 - 1) * CHUNK;
    // Each column is visited every 2.25 s. At full intensity a layer takes 90 s on average.
    let chance = 0.025 * weather.precipitation as f64;
    for z in z0..z0 + CHUNK {
        for x in x0..x0 + CHUNK {
            if hash3(x, batch as i32, z, s.world.terrain.seed) < chance {
                s.world.accumulate_snow(x, z, &s.player);
            }
        }
    }
}

// A forecast samples thousands of instants at the same point. Look up the
// terrain at most once, and only when precipitation can occur.
struct LocalWeather<'a> {
    game: &'a GameSession,
    normal: Vec3,
    frozen: std::cell::OnceCell<bool>,
}

fn frozen(col: &ColumnSample) -> bool {
    col.climate == ClimateZone::Frigid || col.snow_layers > 0 || col.has_ice_cap
}

impl<'a> LocalWeather<'a> {
    fn new(game: &'a GameSession) -> Self {
        let p = &game.player;
        let n = surface_frame(
            p.x as f64,
            p.z as f64,
            game.current_body.size_blocks as f64,
            None,
        )
        .normal;
        Self {
            game,
            normal: Vec3::new(n.x as f32, n.y as f32, n.z as f32),
            frozen: default(),
        }
    }

    fn at(&self, time: f64) -> Conditions {
        let s = self.game;
        if s.scene != SceneMode::Surface {
            return Conditions::default();
        }
        let storms = s.cyclone_basins.at(&s.current_body, time, s.weather_mode);
        conditions_at(
            &s.current_body,
            time,
            self.normal,
            s.weather_mode,
            &storms,
            || {
                *self.frozen.get_or_init(|| {
                    let p = &s.player;
                    frozen(
                        &s.world
                            .terrain
                            .column_at(p.x.floor() as i32, p.z.floor() as i32),
                    )
                })
            },
        )
    }
}

fn conditions_at(
    body: &CelestialBody,
    time: f64,
    normal: Vec3,
    mode: WeatherMode,
    storms: &cyclones::Cyclones,
    ice: impl FnOnce() -> bool,
) -> Conditions {
    let regime = Regime::at(body, time, normal, mode).with_cyclones(storms, normal);
    let kind = body.config.planet_type;
    let snow = mode == WeatherMode::Snow
        || kind == PlanetType::Ice
        || (kind == PlanetType::Life
            && (regime.weight(Nimbostratus) + regime.weight(Cumulonimbus) + regime.cyclone.weight)
                > 0.
            && ice());
    Conditions::at(
        regime,
        time,
        body.seed,
        snow,
        matches!(kind, PlanetType::Desert | PlanetType::Scorched),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::galaxy::Galaxy;

    #[test]
    fn local_cycle_visits_all_genera_and_clear_spells_smoothly() {
        let galaxy = Galaxy::new(12345);
        let body = galaxy
            .home_system()
            .find_body(&galaxy.home_planet_id)
            .unwrap();
        let mut seen = [false; 10];
        let mut events = [false; 4];
        let mut last = None::<Vec3>;
        for tick in 0..36000 {
            let time = tick as f64 * 0.1;
            let sky = Regime::at(body, time, Vec3::Y, WeatherMode::Auto);
            let state = Conditions::at(sky, time, body.seed, false, false);
            if sky.moisture > 0.5 {
                seen[sky.dominant() as usize] = true;
            }
            events[0] |= sky.moisture == 0.;
            events[1] |= state.fog > 0.5;
            events[2] |= state.precipitation > 0.5;
            events[3] |= state.flash > 0.5;
            if sky.moisture == 0. {
                assert_eq!(state.precipitation + state.flash + state.fog, 0.);
            }
            let deck = sky.deck();
            assert!(deck.x + deck.y < crate::sky::FULL_ORBIT as f32);
            if let Some(prev) = last {
                assert!((prev - deck).abs().max_element() < 2.);
            }
            last = Some(deck);
        }
        assert!(events.into_iter().all(|v| v), "events {events:?}");
        assert!(seen.into_iter().all(|v| v), "genera {seen:?}");
    }

    #[test]
    fn a_bare_body_stays_clear_even_in_preview() {
        let galaxy = Galaxy::new(12345);
        let mut body = galaxy
            .home_system()
            .find_body(&galaxy.home_planet_id)
            .unwrap()
            .clone();
        body.config.atmosphere.has_atmosphere = false;
        for mode in [
            WeatherMode::Auto,
            WeatherMode::Snow,
            WeatherMode::Cloud(Cumulonimbus),
        ] {
            let sky = Regime::at(&body, 12., Vec3::Y, mode);
            assert!(!sky.enabled);
            assert_eq!(
                Conditions::at(sky, 12., body.seed, false, false).precipitation,
                0.
            );
        }
    }
}
