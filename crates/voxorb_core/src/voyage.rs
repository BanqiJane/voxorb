//! Multi-planet galaxy save/load store with polar-chart encoding and concurrency revisions.

use crate::blocks::ItemStack;
use crate::boats::Boat;
use crate::container::Container;
use crate::planets::Generation;
use crate::player::{GameMode, Stance};
use crate::surface_topology::{surface_point, wrap_surface_x};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;

mod surface;
mod web;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsQuality {
    Low,
    #[default]
    Medium,
    High,
}

pub const MINIMAP_SIZE_MIN: u16 = 96;
pub const MINIMAP_SIZE_MAX: u16 = 256;
pub const MINIMAP_SIZE_DEFAULT: u16 = 132;

/// Percentages are stored per traveler, independently of graphics presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    pub muted: bool,
    pub master: u8,
    pub music: u8,
    pub ambience: u8,
    pub effects: u8,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            muted: false,
            master: 80,
            music: 45,
            ambience: 60,
            effects: 80,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub audio: AudioSettings,
    pub quality: GraphicsQuality,
    pub render_scale: u32,
    /// Zero keeps the window's normal presentation policy.
    pub max_fps: u32,
    /// Full voxel simulation radius, independent of the distant surface.
    pub render_distance: i32,
    #[serde(default)]
    pub distant_distance: i32,
    pub fov_deg: f32,
    pub mouse_sensitivity: f32,
    pub auto_jump: bool,
    pub keep_inventory: bool,
    pub show_sound_captions: bool,
    pub smooth_lighting: bool,
    pub sun_shadows: bool,
    pub dynamic_lights: bool,
    pub brightness: f32,
    pub show_minimap: bool,
    pub minimap_zoom: u8,
    pub minimap_size: u16,
    pub show_minimap_coords: bool,
    pub show_map_markers: bool,
    pub show_f3: bool,
    pub avoid_visited_regions: bool,
    pub spawn_passive: bool,
    pub spawn_hostile: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            audio: AudioSettings::default(),
            quality: GraphicsQuality::Medium,
            render_scale: 100,
            max_fps: 0,
            render_distance: 4,
            distant_distance: 32,
            fov_deg: 75.0,
            mouse_sensitivity: 0.0022,
            auto_jump: false,
            keep_inventory: false,
            show_sound_captions: false,
            smooth_lighting: true,
            sun_shadows: true,
            dynamic_lights: true,
            brightness: 1.0,
            show_minimap: true,
            minimap_zoom: 2,
            minimap_size: MINIMAP_SIZE_DEFAULT,
            show_minimap_coords: false,
            show_map_markers: true,
            show_f3: false,
            avoid_visited_regions: false,
            spawn_passive: true,
            spawn_hostile: false,
        }
    }
}

impl Settings {
    pub fn apply_quality(&mut self, quality: GraphicsQuality) {
        self.quality = quality;
        self.render_scale = if quality == GraphicsQuality::Low {
            75
        } else {
            100
        };
        (
            self.render_distance,
            self.distant_distance,
            self.sun_shadows,
        ) = match quality {
            GraphicsQuality::Low => (3, 24, false),
            GraphicsQuality::Medium => (4, 32, true),
            GraphicsQuality::High => (6, 48, true),
        };
    }

    pub fn clamp_ranges(&mut self) {
        self.audio.master = self.audio.master.min(100);
        self.audio.music = self.audio.music.min(100);
        self.audio.ambience = self.audio.ambience.min(100);
        self.audio.effects = self.audio.effects.min(100);
        // Older desktop saves used one radius for both visibility and simulation.
        if self.distant_distance == 0 {
            self.render_distance = self.render_distance.min(Self::default().render_distance);
            self.distant_distance = Self::default().distant_distance;
        }
        self.fov_deg = self.fov_deg.clamp(50.0, 110.0);
        self.render_distance = self.render_distance.clamp(2, 12);
        self.render_scale = self.render_scale.clamp(50, 100);
        if !matches!(self.max_fps, 0 | 30 | 45 | 60) {
            self.max_fps = 0;
        }
        self.distant_distance = self.distant_distance.clamp(12, 64);
        self.minimap_zoom = self.minimap_zoom.clamp(1, 3);
        self.minimap_size = self.minimap_size.clamp(MINIMAP_SIZE_MIN, MINIMAP_SIZE_MAX);
        self.mouse_sensitivity = self.mouse_sensitivity.clamp(0.00066, 0.0044);
        self.brightness = self.brightness.clamp(0.4, 1.6);
    }
}

#[cfg(test)]
mod graphics_tests {
    use super::*;

    #[test]
    fn audio_upgrades_legacy_and_partial_saves_and_preserves_zero() {
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(old.audio, AudioSettings::default());
        let mut s: Settings =
            serde_json::from_str(r#"{"audio":{"muted":true,"master":145,"music":0,"effects":33}}"#)
                .unwrap();
        s.clamp_ranges();
        assert_eq!(s.audio.master, 100);
        assert_eq!(s.audio.ambience, old.audio.ambience);
        assert_eq!((s.audio.music, s.audio.effects), (0, 33));
        s.apply_quality(GraphicsQuality::Low);
        let loaded: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(loaded.audio, s.audio);
        assert!(loaded.audio.muted);
    }

    #[test]
    fn upgrade_only_legacy_ranges_and_round_trip_custom_settings() {
        let mut s: Settings =
            serde_json::from_str(r#"{"render_distance":12,"sun_shadows":false,"brightness":1.3}"#)
                .unwrap();
        s.clamp_ranges();
        assert_eq!((s.render_distance, s.distant_distance), (4, 32));
        assert!(!s.sun_shadows);
        assert!(s.dynamic_lights);
        s.dynamic_lights = false;
        assert_eq!(s.brightness, 1.3);
        s.apply_quality(GraphicsQuality::Low);
        assert_eq!(
            (s.render_distance, s.distant_distance, s.render_scale),
            (3, 24, 75)
        );
        s.render_distance = 12;
        s.distant_distance = 64;
        s.max_fps = 45;
        let mut loaded: Settings =
            serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        loaded.clamp_ranges();
        assert_eq!(
            (
                loaded.render_distance,
                loaded.distant_distance,
                loaded.max_fps
            ),
            (12, 64, 45)
        );
        assert_eq!(loaded.quality, GraphicsQuality::Low);
        loaded.apply_quality(GraphicsQuality::High);
        assert!(loaded.sun_shadows);
        assert!(!loaded.dynamic_lights);
        assert_eq!(loaded.render_scale, 100);
        assert_eq!(loaded.max_fps, 45);
    }

    #[test]
    fn gameplay_and_caption_options_are_opt_in_for_new_and_existing_travelers() {
        let mut legacy: Settings = serde_json::from_str("{}").unwrap();
        for s in [&Settings::default(), &legacy] {
            assert!(!s.auto_jump && !s.keep_inventory && !s.show_sound_captions);
        }
        legacy.auto_jump = true;
        legacy.keep_inventory = true;
        legacy.show_sound_captions = true;
        let json = serde_json::to_string(&legacy).unwrap();
        let restored: Settings = serde_json::from_str(&json).unwrap();
        assert!(restored.auto_jump && restored.keep_inventory && restored.show_sound_captions);
    }

    #[test]
    fn minimap_size_and_coords_default_clamp_and_round_trip() {
        let legacy: Settings = serde_json::from_str(r#"{"minimap_zoom":3}"#).unwrap();
        assert_eq!(legacy.minimap_zoom, 3);
        assert_eq!(legacy.minimap_size, MINIMAP_SIZE_DEFAULT);
        assert!(!legacy.show_minimap_coords);

        let mut s = Settings {
            minimap_size: MINIMAP_SIZE_MAX + 50,
            ..Default::default()
        };
        s.clamp_ranges();
        assert_eq!(s.minimap_size, MINIMAP_SIZE_MAX);
        s.minimap_size = 10;
        s.clamp_ranges();
        assert_eq!(s.minimap_size, MINIMAP_SIZE_MIN);
        s.minimap_size = 204;
        s.show_minimap_coords = true;
        let loaded: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(loaded.minimap_size, 204);
        assert!(loaded.show_minimap_coords);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfaceChart {
    #[serde(alias = "systemId")]
    pub system_id: String,
    #[serde(alias = "bodyId")]
    pub body_id: String,
    pub x: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaypointSave {
    #[serde(alias = "systemId")]
    pub system_id: String,
    #[serde(default, alias = "planetId", deserialize_with = "web::optional_id")]
    pub planet_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FlightCheckpoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    #[serde(default)]
    pub roll: f64,
    #[serde(default, alias = "surfaceChart")]
    pub surface_chart: Option<SurfaceChart>,
    #[serde(default, alias = "targetSystemId")]
    pub target_system_id: Option<String>,
    #[serde(default, alias = "targetBodyId")]
    pub target_body_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurrentLocation {
    #[serde(alias = "systemId")]
    pub system_id: String,
    #[serde(alias = "bodyId")]
    pub body_id: String,
    #[serde(default)]
    pub flight: Option<FlightCheckpoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TravelerSave {
    #[serde(default)]
    pub wardrobe: crate::appearance::Wardrobe,
    pub inventory: Vec<Option<ItemStack>>,
    pub armor: [Option<ItemStack>; 4],
    pub hp: i32,
    pub air: f32,
    pub gamemode: GameMode,
    pub selected_slot: usize,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overflow: Vec<ItemStack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SurfacePlayerPose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    #[serde(default)]
    pub yaw: f64,
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub roll: f64,
    #[serde(default)]
    pub stance: Stance,
    #[serde(default, alias = "polarChart")]
    pub polar_chart: bool,
    #[serde(default)]
    pub flying: bool,
    #[serde(default, alias = "autoLand")]
    pub auto_land: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceMarker {
    pub x: i32,
    pub z: i32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SurfaceSave {
    pub time: f64,
    #[serde(default, skip_serializing_if = "crate::world::RegionVisits::is_empty")]
    pub region_visits: crate::world::RegionVisits,
    /// `"cx|cz"` -> `"lx,y,lz"` -> block_id
    #[serde(default)]
    pub edits: HashMap<String, HashMap<String, u8>>,
    /// `"wx,y,wz"` -> meta
    #[serde(default)]
    pub meta: HashMap<String, u8>,
    #[serde(default)]
    pub containers: HashMap<String, Container>,
    #[serde(default)]
    pub signs: HashMap<String, [String; 4]>,
    #[serde(default)]
    pub boats: Vec<Boat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_fish: Vec<crate::mobs::KeptFish>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept_animals: Vec<crate::mobs::KeptAnimal>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shorn_sheep: Vec<crate::mobs::ShornSheep>,
    #[serde(default)]
    pub persistent_leaves: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub planted: Vec<(crate::world::BlockPos, crate::trees::TreePart)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub growing: Vec<(crate::world::BlockPos, crate::growth::GrowingTree)>,
    #[serde(default)]
    pub bone_meal_uses: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forest: Vec<(crate::world::BlockPos, crate::growth::TreeStage)>,
    #[serde(default)]
    pub player: Option<SurfacePlayerPose>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map_marker: Option<SurfaceMarker>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GalaxySave {
    #[serde(default)]
    pub generation: Generation,
    pub revision: u64,
    pub simulation_seconds: f64,
    pub current: CurrentLocation,
    #[serde(default)]
    pub waypoint: Option<WaypointSave>,
    #[serde(default)]
    pub traveler: Option<TravelerSave>,
    #[serde(default)]
    pub surfaces: HashMap<String, SurfaceSave>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoyageStore {
    pub v: u32,
    pub latest_seed: i32,
    pub galaxies: HashMap<String, GalaxySave>,
}

impl Default for GalaxySave {
    fn default() -> Self {
        Self {
            generation: Generation::CURRENT,
            revision: 0,
            simulation_seconds: 0.0,
            current: CurrentLocation {
                system_id: "home".into(),
                body_id: "p2".into(),
                flight: None,
            },
            waypoint: None,
            traveler: None,
            surfaces: HashMap::new(),
        }
    }
}

impl VoyageStore {
    pub fn new(seed: i32) -> Self {
        Self {
            v: 1,
            latest_seed: seed,
            galaxies: HashMap::from([(seed.to_string(), GalaxySave::default())]),
        }
    }

    pub fn load_from_file(path: &Path) -> io::Result<Self> {
        let data = fs::read(path)?;
        let store: Self = serde_json::from_slice(&data).map_err(invalid)?;
        if store.v != 1 || !store.galaxies.contains_key(&store.latest_seed.to_string()) {
            return Err(invalid("存档版本或最近星区无效"));
        }
        Ok(store)
    }

    /// Commit only the active galaxy, retaining other regions saved by another game window.
    /// A stale window must never silently roll back a newer revision of this galaxy.
    pub fn save_to_file(&mut self, path: &Path) -> io::Result<()> {
        let key = self.latest_seed.to_string();
        let rev = self
            .galaxies
            .get(&key)
            .ok_or_else(|| invalid("缺少当前星区"))?
            .revision;
        let next = rev
            .checked_add(1)
            .ok_or_else(|| invalid("存档版本号过大"))?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_added_extension("lock"))?;
        lock.try_lock()
            .map_err(|_| io::Error::new(io::ErrorKind::WouldBlock, "其他进程正在写入存档"))?;
        match Self::load_from_file(path) {
            Ok(disk) => {
                if disk.galaxies.get(&key).map_or(0, |g| g.revision) != rev {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "该星区已在另一窗口更新，为保护新进度已停止覆盖",
                    ));
                }
                for (other, galaxy) in disk.galaxies {
                    if other != key {
                        self.galaxies.insert(other, galaxy);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.galaxies.get_mut(&key).unwrap().revision = next;
        let result = self.atomic_write(path, false);
        if result.is_err() {
            self.galaxies.get_mut(&key).unwrap().revision = rev;
        }
        result
    }

    /// Import explicitly, and only into a new file. No browser profile access is required.
    pub fn import_web(source: &Path, destination: &Path) -> io::Result<Self> {
        let store = Self::from_web_json(&fs::read(source)?)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        store.atomic_write(destination, true)?;
        Ok(store)
    }

    fn atomic_write(&self, path: &Path, create_only: bool) -> io::Result<()> {
        // Keep the previous file intact until the replacement has been flushed to disk.
        let tmp = path.with_added_extension(format!("{}.tmp", std::process::id()));
        let mut file = File::create_new(&tmp)?;
        let result = (|| {
            let bytes = serde_json::to_vec(self).map_err(invalid)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            if create_only {
                // A link publishes the fully written file without replacing an existing destination.
                fs::hard_link(&tmp, path)
            } else {
                fs::rename(&tmp, path)
            }
        })();
        if result.is_err() || create_only {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    pub fn surface_key(system_id: &str, body_id: &str) -> String {
        format!("{system_id}/{body_id}")
    }
}

fn invalid(e: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

/// Encodes `(x, z)` onto canonical chart plus `polar_chart` flag (`encodeSurfacePosition`).
pub fn encode_surface_position(x: f64, z: f64, size: f64) -> (f64, f64, bool) {
    if size <= 0.0 {
        return (x, z, false);
    }
    let lon = wrap_surface_x(x % size, size);
    let lat = wrap_surface_x(z % (2.0 * size), 2.0 * size);
    let pt = surface_point(lon, lat, size);
    (pt.x, pt.z, pt.flip_z)
}

/// Restores polar mirror chart when `polar_chart` is true (`readSavedSurface`).
pub fn decode_surface_position(x: f64, z: f64, polar_chart: bool, size: f64) -> (f64, f64) {
    if !polar_chart || size <= 0.0 {
        return (x, z);
    }
    let half = size * 0.5;
    if x >= -half && x < half && z.abs() <= half {
        let rx = wrap_surface_x(x - half, size);
        let rz = (if z > 0.0 { size } else { -size }) - z;
        (rx, rz)
    } else {
        (x, z)
    }
}
