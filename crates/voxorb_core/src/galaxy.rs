//! Procedural galaxy, star spectral classes, habitable zones, planets, and moons.

use crate::noise::{hash2, hash3, js_to_i32};
use crate::planets::{create_planet, Generation, PlanetConfig, PlanetType, Richness};
use crate::terrain_common::CHUNK;
use std::collections::{HashMap, VecDeque};
use std::f64::consts::TAU;

pub const PLANET_SIZE_SCALE: i32 = 50;
pub const MAX_SIZE_SCALE: i32 = 10;
pub const GALAXY_CELL_SIZE: f64 = 12.0;
pub const SIZE_STEP: i32 = CHUNK * 2 * PLANET_SIZE_SCALE; // 1600
pub const MIN_MOON_SIZE: i32 = 512 * PLANET_SIZE_SCALE; // 25600
pub const HOME_MAX_MOON_SIZE: i32 = 1536 * PLANET_SIZE_SCALE; // 76800
pub const MAX_MOON_SIZE: i32 = 1536 * PLANET_SIZE_SCALE * MAX_SIZE_SCALE; // 768000
pub const MIN_PLANET_SIZE: i32 = 1024 * PLANET_SIZE_SCALE; // 51200
pub const HOME_MAX_PLANET_SIZE: i32 = 4096 * PLANET_SIZE_SCALE; // 204800
const LEGACY_MAX_PLANET_SIZE: i32 = HOME_MAX_PLANET_SIZE * MAX_SIZE_SCALE;
pub const MAX_PLANET_SIZE: i32 = LEGACY_MAX_PLANET_SIZE * 9 / 8; // 2,304,000

const UINT32_RANGE: f64 = 4294967296.0;
const STARTER_CLEARANCE: f64 = 30.0;
const MAX_CACHED_SYSTEMS: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpectralClass {
    M,
    K,
    G,
    F,
    A,
}

#[derive(Debug, Clone, Copy)]
pub struct StarSpec {
    pub class: SpectralClass,
    pub spectral_type: &'static str,
    pub label: &'static str,
    pub color: [u8; 3],
    pub luminosity: f64,
    pub mass: f64,
    pub temperature: f64,
}

pub fn star_spec(class: SpectralClass) -> StarSpec {
    match class {
        SpectralClass::M => StarSpec {
            class,
            spectral_type: "M4V",
            label: "红矮星",
            color: [0xff, 0x8f, 0x74],
            luminosity: 0.008,
            mass: 0.21,
            temperature: 3200.0,
        },
        SpectralClass::K => StarSpec {
            class,
            spectral_type: "K2V",
            label: "橙矮星",
            color: [0xff, 0xb4, 0x78],
            luminosity: 0.37,
            mass: 0.78,
            temperature: 5050.0,
        },
        SpectralClass::G => StarSpec {
            class,
            spectral_type: "G2V",
            label: "黄矮星",
            color: [0xff, 0xdc, 0x93],
            luminosity: 1.0,
            mass: 1.0,
            temperature: 5772.0,
        },
        SpectralClass::F => StarSpec {
            class,
            spectral_type: "F5V",
            label: "黄白主序星",
            color: [0xff, 0xf1, 0xca],
            luminosity: 3.1,
            mass: 1.32,
            temperature: 6500.0,
        },
        SpectralClass::A => StarSpec {
            class,
            spectral_type: "A7V",
            label: "白色主序星",
            color: [0xb7, 0xd2, 0xff],
            luminosity: 9.3,
            mass: 1.74,
            temperature: 7800.0,
        },
    }
}

#[derive(Debug, Clone, Copy)]
pub struct HabitableZone {
    pub inner: f64,
    pub outer: f64,
}

impl HabitableZone {
    pub fn for_star(star: StarSpec) -> Self {
        Self {
            inner: (star.luminosity / 1.1).sqrt(),
            outer: (star.luminosity / 0.35).sqrt(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CelestialBody {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub is_moon: bool,
    pub moon_index: usize,
    pub orbit_au: f64,
    pub angle: f64,
    pub inclination: f64,
    pub node: f64,
    pub axial_tilt: f64,
    pub in_habitable_zone: bool,
    pub size_blocks: i32,
    pub seed: i32,
    pub config: PlanetConfig,
}

#[derive(Debug, Clone)]
pub struct StarSystem {
    pub id: String,
    pub name: String,
    pub index: usize,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub star: StarSpec,
    pub habitable_zone: HabitableZone,
    pub planets: Vec<CelestialBody>,
    pub moons: Vec<CelestialBody>,
}

impl StarSystem {
    pub fn bodies(&self) -> Vec<&CelestialBody> {
        self.planets.iter().chain(self.moons.iter()).collect()
    }

    pub fn find_body(&self, body_id: &str) -> Option<&CelestialBody> {
        self.planets
            .iter()
            .chain(self.moons.iter())
            .find(|b| b.id == body_id)
    }

    pub fn planet_moons(&self, planet_id: &str) -> Vec<&CelestialBody> {
        self.moons
            .iter()
            .filter(|m| m.parent_id.as_deref() == Some(planet_id))
            .collect()
    }
}

const SYSTEM_NAMES: [&str; 24] = [
    "白露", "霜环", "流火", "琉璃", "微光", "长风", "飞虹", "银潮", "永昼", "静海", "星帆", "晨雾",
    "云梢", "余晖", "暮雪", "苍岚", "秋水", "紫穹", "北辰", "流银", "雁回", "日晕", "青峦", "弦月",
];
const ORBIT_NAMES: [&str; 7] = ["Ⅰ", "Ⅱ", "Ⅲ", "Ⅳ", "Ⅴ", "Ⅵ", "Ⅶ"];
const MOON_NAMES: [&str; 4] = ["卫一", "卫二", "卫三", "卫四"];
const HOME_NAMES: [&str; 5] = ["赤砂", "青屿", "远潮", "灰脊", "寒镜"];
const HOME_TYPES: [PlanetType; 4] = [
    PlanetType::Desert,
    PlanetType::Life,
    PlanetType::Ocean,
    PlanetType::Mineral,
];

fn star_heat(orbit_au: f64, zone: HabitableZone) -> f64 {
    ((zone.inner / orbit_au) - 1.0) / 3.0
}

fn size_range(ty: PlanetType, home: bool, generation: Generation) -> (i32, i32) {
    if ty == PlanetType::Life && !home && generation == Generation::Continents {
        return (2560 * PLANET_SIZE_SCALE, MAX_PLANET_SIZE);
    }
    let (lo, hi) = match ty {
        PlanetType::Life => (2560, 4096),
        PlanetType::Mineral => (1024, 2944),
        PlanetType::Ocean => (2816, 4096),
        PlanetType::Desert => (1536, 3328),
        PlanetType::Ice => (2048, 3584),
        PlanetType::Scorched => (1280, 3072),
    };
    let mult = if home { 1 } else { MAX_SIZE_SCALE };
    (lo * PLANET_SIZE_SCALE, hi * PLANET_SIZE_SCALE * mult)
}

fn life_chance(class: SpectralClass) -> f64 {
    match class {
        SpectralClass::M => 0.38,
        SpectralClass::K => 0.58,
        SpectralClass::G => 0.54,
        SpectralClass::F => 0.40,
        SpectralClass::A => 0.16,
    }
}

fn spaced_orbits<F: Fn(i32) -> f64>(
    count: usize,
    start: f64,
    end: f64,
    draw: &F,
    channel: i32,
) -> Vec<f64> {
    if count == 0 {
        return Vec::new();
    }
    let width = (end - start) / count as f64;
    (0..count)
        .map(|i| start + (i as f64 + 0.2 + draw(channel + i as i32) * 0.6) * width)
        .collect()
}

fn create_orbits<F: Fn(i32) -> f64>(zone: HabitableZone, draw: &F) -> Vec<f64> {
    let count = 4 + (draw(2) * 4.0).floor() as usize;
    let inner_count = if count > 4 && draw(3) < 0.48 { 2 } else { 1 };
    let habitable_count = if draw(4) < 0.44 { 2 } else { 1 };
    let outer_count = count.saturating_sub(inner_count + habitable_count);
    let mut out = Vec::with_capacity(count + 1);
    out.extend(spaced_orbits(
        inner_count,
        zone.inner * 0.22,
        zone.inner * 0.9,
        draw,
        10,
    ));
    out.extend(spaced_orbits(
        habitable_count,
        zone.inner,
        zone.outer,
        draw,
        20,
    ));
    out.extend(spaced_orbits(
        outer_count,
        zone.outer * 1.12,
        zone.outer * 3.7,
        draw,
        30,
    ));
    out
}

fn choose_terrain(
    orbit_au: f64,
    zone: HabitableZone,
    habitability: f64,
    class: SpectralClass,
    roll: f64,
    scorch_roll: f64,
) -> PlanetType {
    if orbit_au < zone.inner {
        let heat = star_heat(orbit_au, zone).clamp(0.0, 1.0);
        if scorch_roll < 0.05 + 0.55 * heat {
            return PlanetType::Scorched;
        }
        return if roll < 0.72 {
            PlanetType::Desert
        } else {
            PlanetType::Mineral
        };
    }
    if orbit_au > zone.outer {
        return if roll < 0.64 {
            PlanetType::Mineral
        } else {
            PlanetType::Desert
        };
    }
    let life = life_chance(class) * (0.76 + 0.24 * habitability);
    if roll < life {
        PlanetType::Life
    } else if roll < life + 0.25 {
        PlanetType::Ocean
    } else if roll < life + 0.41 {
        PlanetType::Desert
    } else {
        PlanetType::Mineral
    }
}

fn choose_moon_terrain(in_hz: bool, roll: f64) -> PlanetType {
    if roll < 0.50 {
        PlanetType::Mineral
    } else if roll < 0.88 {
        PlanetType::Desert
    } else if !in_hz || roll < 0.94 {
        PlanetType::Ice
    } else if roll < 0.98 {
        PlanetType::Ocean
    } else {
        PlanetType::Life
    }
}

fn create_moons(
    seed: i32,
    system_index: usize,
    planet: &CelestialBody,
    orbit_index: usize,
    is_home_planet: bool,
    zone: HabitableZone,
    home: bool,
) -> Vec<CelestialBody> {
    let roll = |c: i32| {
        hash3(
            system_index as i32,
            orbit_index as i32,
            c,
            seed ^ 0x6a09_e667,
        )
    };
    let max_planet_size = if home {
        HOME_MAX_PLANET_SIZE
    } else if planet.config.generation == Generation::Continents
        && planet.config.planet_type == PlanetType::Life
    {
        MAX_PLANET_SIZE
    } else {
        LEGACY_MAX_PLANET_SIZE
    };
    let size_norm = ((planet.size_blocks - MIN_PLANET_SIZE) as f64
        / (max_planet_size - MIN_PLANET_SIZE) as f64)
        .clamp(0.0, 1.0);
    let has_moon_chance = 0.25 + 0.60 * size_norm;
    if !is_home_planet && roll(1) >= has_moon_chance {
        return Vec::new();
    }
    let max_moons = if size_norm < 0.25 {
        1
    } else if size_norm < 0.58 {
        2
    } else if size_norm < 0.83 {
        3
    } else {
        4
    };
    let mut count = 1usize;
    for m in 1..max_moons {
        if roll(10 + m) < 0.22 + 0.44 * size_norm {
            count += 1;
        } else {
            break;
        }
    }

    let cap = if home {
        HOME_MAX_MOON_SIZE
    } else {
        MAX_MOON_SIZE
    };
    let max_for_host =
        MIN_MOON_SIZE.max(cap.min(
            (((planet.size_blocks as f64 * 0.45) / SIZE_STEP as f64).floor() as i32) * SIZE_STEP,
        ));
    let steps = (max_for_host - MIN_MOON_SIZE) / SIZE_STEP;
    let size_exp = 1.35 - 0.65 * size_norm;
    let host_heat = if !planet.in_habitable_zone {
        star_heat(planet.orbit_au, zone).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let mut moons = Vec::with_capacity(count);
    for (m, moon_name) in MOON_NAMES.iter().enumerate().take(count) {
        let base = 100 + (m as i32) * 10;
        let size_blocks = max_for_host.min(
            MIN_MOON_SIZE
                + (roll(base + 1).powf(size_exp) * (steps + 1) as f64).floor() as i32 * SIZE_STEP,
        );
        let scorch_chance = host_heat * 0.45 * (1.0 - m as f64 * 0.24).max(0.18);
        let ty = if scorch_chance > 0.0 && roll(base + 7) < scorch_chance {
            PlanetType::Scorched
        } else {
            choose_moon_terrain(planet.in_habitable_zone, roll(base + 2))
        };
        let richness = if ty == PlanetType::Life {
            let r = roll(base + 3);
            if r < 0.45 {
                Richness::Sparse
            } else if r > 0.85 {
                Richness::Lush
            } else {
                Richness::Normal
            }
        } else {
            Richness::Normal
        };
        let mut config = create_planet(ty, richness, Some(roll(base + 8)));
        config.generation = planet.config.generation;
        config.allow_life = planet.in_habitable_zone;
        moons.push(CelestialBody {
            id: format!("{}m{}", planet.id, m + 1),
            name: format!("{} {}", planet.name, moon_name),
            parent_id: Some(planet.id.clone()),
            is_moon: true,
            moon_index: m,
            orbit_au: planet.orbit_au,
            angle: roll(base + 4) * TAU,
            inclination: (roll(base + 5) - 0.5) * 0.26,
            node: roll(base + 9) * TAU,
            axial_tilt: 0.008 + roll(base + 10) * 0.055,
            in_habitable_zone: planet.in_habitable_zone,
            size_blocks,
            seed: js_to_i32(roll(base + 6) * UINT32_RANGE),
            config,
        });
    }
    moons
}

fn create_system(
    seed: i32,
    index: usize,
    [x, y, z]: [f64; 3],
    generation: Generation,
    custom_id: Option<String>,
    custom_name: Option<String>,
) -> StarSystem {
    let draw = |c: i32| hash2(index as i32, c, seed ^ 0x1931_b7f7);
    let home = index == 0;
    let name_offset = (hash2(82, 41, seed) * 24.0).floor() as usize;
    let id = custom_id.unwrap_or_else(|| {
        if home {
            "home".to_string()
        } else {
            format!("s{index}")
        }
    });
    let name = custom_name.unwrap_or_else(|| {
        if home {
            "晨曦系".to_string()
        } else {
            format!("{}系", SYSTEM_NAMES[(index - 1 + name_offset) % 24])
        }
    });

    let nearby = [
        SpectralClass::G,
        SpectralClass::M,
        SpectralClass::K,
        SpectralClass::F,
        SpectralClass::A,
    ];
    let spectral_class = if index < nearby.len() {
        nearby[index]
    } else {
        let r = draw(1);
        if r < 0.54 {
            SpectralClass::M
        } else if r < 0.78 {
            SpectralClass::K
        } else if r < 0.91 {
            SpectralClass::G
        } else if r < 0.98 {
            SpectralClass::F
        } else {
            SpectralClass::A
        }
    };

    let star = star_spec(spectral_class);
    let zone = HabitableZone::for_star(star);

    let mut orbits = if home {
        vec![
            0.39 + draw(10) * 0.34,
            1.0,
            1.29 + draw(20) * 0.25,
            2.16 + draw(30) * 1.38,
        ]
    } else {
        create_orbits(zone, &draw)
    };

    let has_ice_planet = home || (orbits.len() < 7 && draw(5) < 0.55);
    if has_ice_planet {
        let last = *orbits.last().unwrap_or(&zone.outer);
        orbits.push(last + zone.outer * (0.55 + draw(6) * 0.5));
    }

    let first_hz_idx = orbits
        .iter()
        .position(|&au| au >= zone.inner && au <= zone.outer);
    let base_name = name.strip_suffix('系').unwrap_or(&name);

    let mut planets = Vec::with_capacity(orbits.len());
    let mut moons = Vec::new();
    let last_orbit = orbits.len().saturating_sub(1);

    for (orbit_index, &orbit_au) in orbits.iter().enumerate() {
        let roll = |c: i32| hash3(index as i32, orbit_index as i32, c, seed ^ 0x572a_cd19);
        let in_hz = orbit_au >= zone.inner && orbit_au <= zone.outer;
        let habitability = (1.0
            - ((2.0 * orbit_au - zone.inner - zone.outer) / (zone.outer - zone.inner)).abs())
        .max(0.0);
        let nearby_life = (index == 1 || index == 2) && first_hz_idx == Some(orbit_index);

        let (ty, richness) = if has_ice_planet && orbit_index == last_orbit {
            (PlanetType::Ice, Richness::Normal)
        } else if home {
            (HOME_TYPES[orbit_index], Richness::Normal)
        } else if nearby_life {
            (
                PlanetType::Life,
                if index == 1 {
                    Richness::Sparse
                } else {
                    Richness::Lush
                },
            )
        } else {
            let t = choose_terrain(
                orbit_au,
                zone,
                habitability,
                spectral_class,
                roll(1),
                roll(6),
            );
            let rich = if t == PlanetType::Life {
                let score = roll(2) * 0.8 + habitability * 0.2;
                if score < 0.32 {
                    Richness::Sparse
                } else if score > 0.69 {
                    Richness::Lush
                } else {
                    Richness::Normal
                }
            } else {
                Richness::Normal
            };
            (t, rich)
        };

        let is_home_planet = home && ty == PlanetType::Life;
        let size_blocks = if is_home_planet {
            3072 * PLANET_SIZE_SCALE // 153600
        } else {
            let (min_s, max_s) = size_range(ty, home, generation);
            let steps = (max_s - min_s) / SIZE_STEP;
            min_s + (roll(3) * (steps + 1) as f64).floor() as i32 * SIZE_STEP
        };

        let body_name = if home && orbit_index < HOME_NAMES.len() {
            HOME_NAMES[orbit_index].to_string()
        } else {
            format!(
                "{} {}",
                base_name,
                ORBIT_NAMES[orbit_index % ORBIT_NAMES.len()]
            )
        };

        let mut config = create_planet(ty, richness, Some(roll(7)));
        config.generation = generation;
        config.allow_life = in_hz;

        let planet = CelestialBody {
            id: format!("p{}", orbit_index + 1),
            name: body_name,
            parent_id: None,
            is_moon: false,
            moon_index: 0,
            orbit_au,
            angle: roll(4) * TAU,
            inclination: if home && orbit_index == 1 {
                0.0
            } else {
                (roll(8) - 0.5) * 0.10
            },
            node: if home && orbit_index == 1 {
                0.0
            } else {
                roll(9) * TAU
            },
            axial_tilt: if is_home_planet {
                0.4084
            } else {
                0.035 + roll(10) * 0.52
            },
            in_habitable_zone: in_hz,
            size_blocks,
            seed: if is_home_planet {
                seed
            } else {
                js_to_i32(roll(5) * UINT32_RANGE)
            },
            config,
        };

        let p_moons = create_moons(
            seed,
            index,
            &planet,
            orbit_index,
            is_home_planet,
            zone,
            home,
        );
        moons.extend(p_moons);
        planets.push(planet);
    }

    StarSystem {
        id,
        name,
        index,
        x,
        y,
        z,
        star,
        habitable_zone: zone,
        planets,
        moons,
    }
}

pub struct Galaxy {
    pub seed: i32,
    generation: Generation,
    pub starter_systems: Vec<StarSystem>,
    pub home_system_id: String,
    pub home_planet_id: String,
    cache: HashMap<String, StarSystem>,
    cache_order: VecDeque<String>,
}

impl Galaxy {
    pub fn new(seed: i32) -> Self {
        Self::with_generation(seed, Generation::Continents)
    }

    pub fn with_generation(seed: i32, generation: Generation) -> Self {
        let mut starter = Vec::with_capacity(25);
        starter.push(create_system(seed, 0, [0.0; 3], generation, None, None));

        let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
        let shells = [(7.5_f64, 6usize), (15.5, 8), (25.0, 10)];
        for (s, &(radius, count)) in shells.iter().enumerate() {
            let rotation = hash2(s as i32, 1, seed ^ (0x8fe9_3b22_u32 as i32)) * TAU;
            let tilt = (hash2(s as i32, 4, seed ^ (0x8fe9_3b22_u32 as i32)) - 0.5) * 0.9;
            for i in 0..count {
                let index = starter.len();
                let vertical = 1.0 - 2.0 * ((i as f64 + 0.5) / count as f64);
                let ring = (1.0 - vertical * vertical).max(0.0).sqrt();
                let angle = rotation
                    + i as f64 * golden_angle
                    + (hash2(index as i32, 2, seed) - 0.5) * 0.52;
                let distance = radius + (hash2(index as i32, 3, seed) - 0.5) * 4.0;
                let x = angle.cos() * ring * distance;
                let z0 = angle.sin() * ring * distance;
                let y0 = vertical * distance;
                let y = y0 * tilt.cos() - z0 * tilt.sin();
                let z = y0 * tilt.sin() + z0 * tilt.cos();
                starter.push(create_system(
                    seed,
                    index,
                    [x, y, z],
                    generation,
                    None,
                    None,
                ));
            }
        }

        Self {
            seed,
            generation,
            starter_systems: starter,
            home_system_id: "home".to_string(),
            home_planet_id: "p2".to_string(),
            cache: HashMap::new(),
            cache_order: VecDeque::new(),
        }
    }

    pub fn home_system(&self) -> &StarSystem {
        &self.starter_systems[0]
    }

    pub fn star_in_cell(&self, cx: i64, cy: i64, cz: i64) -> Option<(i32, f64, f64, f64)> {
        let hi_x = (cx as f64 / UINT32_RANGE).floor() as i32;
        let hi_y = (cy as f64 / UINT32_RANGE).floor() as i32;
        let hi_z = (cz as f64 / UINT32_RANGE).floor() as i32;
        let high = hash3(hi_x, hi_y, hi_z, self.seed ^ 0x2382_af31);
        let cell_seed = js_to_i32(
            hash3(
                cx as i32,
                cy as i32,
                cz as i32,
                js_to_i32(high * UINT32_RANGE),
            ) * UINT32_RANGE,
        );
        let x = (cx as f64 + 0.18 + hash3(0, 1, 0, cell_seed) * 0.64) * GALAXY_CELL_SIZE;
        let y = (cy as f64 + 0.18 + hash3(0, 2, 0, cell_seed) * 0.64) * GALAXY_CELL_SIZE;
        let z = (cz as f64 + 0.18 + hash3(0, 3, 0, cell_seed) * 0.64) * GALAXY_CELL_SIZE;
        if (x * x + y * y + z * z).sqrt() < STARTER_CLEARANCE {
            return None;
        }
        Some((cell_seed, x, y, z))
    }

    fn insert_cache(&mut self, sys: StarSystem) {
        let id = sys.id.clone();
        if self.cache.contains_key(&id) {
            return;
        }
        if self.cache_order.len() >= MAX_CACHED_SYSTEMS {
            if let Some(old) = self.cache_order.pop_front() {
                self.cache.remove(&old);
            }
        }
        self.cache_order.push_back(id.clone());
        self.cache.insert(id, sys);
    }

    pub fn get_system(&mut self, id: &str) -> Option<StarSystem> {
        if let Some(s) = self.starter_systems.iter().find(|s| s.id == id) {
            return Some(s.clone());
        }
        if let Some(s) = self.cache.get(id) {
            return Some(s.clone());
        }
        let rest = id.strip_prefix('g')?;
        let mut parts = rest.split(':');
        let cx: i64 = parts.next()?.parse().ok()?;
        let cy: i64 = parts.next()?.parse().ok()?;
        let cz: i64 = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let (cell_seed, x, y, z) = self.star_in_cell(cx, cy, cz)?;
        let prefix = SYSTEM_NAMES[(hash2(0, 3, cell_seed) * 24.0).floor() as usize % 24];
        let name = format!("{prefix} {cx}·{cy}·{cz}系");
        let sys = create_system(
            cell_seed,
            25,
            [x, y, z],
            self.generation,
            Some(id.to_string()),
            Some(name),
        );
        self.insert_cache(sys.clone());
        Some(sys)
    }

    pub fn systems_near(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        radius_ly: f64,
        limit: usize,
    ) -> Vec<StarSystem> {
        let r2 = radius_ly * radius_ly;
        let mut results: Vec<(f64, StarSystem)> = Vec::new();
        for s in &self.starter_systems {
            let d2 = (s.x - x).powi(2) + (s.y - y).powi(2) + (s.z - z).powi(2);
            if d2 <= r2 {
                results.push((d2, s.clone()));
            }
        }

        let min_cx = ((x - radius_ly) / GALAXY_CELL_SIZE).floor() as i64;
        let max_cx = ((x + radius_ly) / GALAXY_CELL_SIZE).floor() as i64;
        let min_cy = ((y - radius_ly) / GALAXY_CELL_SIZE).floor() as i64;
        let max_cy = ((y + radius_ly) / GALAXY_CELL_SIZE).floor() as i64;
        let min_cz = ((z - radius_ly) / GALAXY_CELL_SIZE).floor() as i64;
        let max_cz = ((z + radius_ly) / GALAXY_CELL_SIZE).floor() as i64;

        let count_cells = (max_cx - min_cx + 1)
            .saturating_mul(max_cy - min_cy + 1)
            .saturating_mul(max_cz - min_cz + 1);

        if count_cells <= 65536 {
            for cx in min_cx..=max_cx {
                for cy in min_cy..=max_cy {
                    for cz in min_cz..=max_cz {
                        if let Some((cell_seed, sx, sy, sz)) = self.star_in_cell(cx, cy, cz) {
                            let d2 = (sx - x).powi(2) + (sy - y).powi(2) + (sz - z).powi(2);
                            if d2 <= r2 {
                                let id = format!("g{cx}:{cy}:{cz}");
                                let sys = if let Some(cached) = self.cache.get(&id) {
                                    cached.clone()
                                } else {
                                    let prefix = SYSTEM_NAMES
                                        [(hash2(0, 3, cell_seed) * 24.0).floor() as usize % 24];
                                    let name = format!("{prefix} {cx}·{cy}·{cz}系");
                                    let s = create_system(
                                        cell_seed,
                                        25,
                                        [sx, sy, sz],
                                        self.generation,
                                        Some(id.clone()),
                                        Some(name),
                                    );
                                    self.insert_cache(s.clone());
                                    s
                                };
                                results.push((d2, sys));
                            }
                        }
                    }
                }
            }
        }

        results.sort_by(|a, b| a.0.total_cmp(&b.0));
        results.into_iter().take(limit).map(|(_, s)| s).collect()
    }
}
