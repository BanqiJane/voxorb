//! Shared Bevy resources: game session, settings, UI modal state, and space flight state.

use bevy::prelude::*;
use bevy::tasks::{block_on, poll_once, AsyncComputeTaskPool, Task};
use std::collections::HashMap;
use std::ops::{Add, Sub};
use std::path::PathBuf;
use voxorb_core::blocks::ItemStack;
use voxorb_core::boats::Boat;
use voxorb_core::drops::DropManager;
use voxorb_core::eclipse::{eclipse_coverage, eclipse_label, Occluder, Vec3d};
use voxorb_core::galaxy::{CelestialBody, Galaxy, StarSystem};
use voxorb_core::mobs::MobManager;
use voxorb_core::orbit_diagram::OrbitViewState;
use voxorb_core::orbits::{
    body_orientation, body_spin_axis, seconds_for_solar_time, solar_time_of_day,
    surface_sun_direction,
};
use voxorb_core::perspective::Perspective;
use voxorb_core::planet_frame::{
    space_planet_radius, surface_to_space, vector_heading, Pose, HANDOFF_ALTITUDE, SURFACE_EYE,
};
use voxorb_core::planets::PlanetTerrain;
use voxorb_core::player::{GameMode, PlayerState, RayHit, Stance};
use voxorb_core::space_navigation::{
    space_planet_entry_radius, space_planet_position, space_system_position, space_system_radius,
};
use voxorb_core::surface_topology::surface_point;
use voxorb_core::voyage::{
    CurrentLocation, FlightCheckpoint, SurfaceChart, SurfaceMarker, SurfaceSave, TravelerSave,
    VoyageStore, WaypointSave,
};
use voxorb_core::water::WaterSim;
use voxorb_core::world::{BlockPos, ChunkKey, World};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SceneMode {
    #[default]
    Surface,
    Space,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ActiveModal {
    #[default]
    None,
    Pause,
    Wardrobe,
    BoatPassenger,
    Inventory {
        station: voxorb_core::crafting::Station,
    },
    Container {
        primary: BlockPos,
        partner: Option<BlockPos>,
        title: String,
    },
    Sign {
        pos: BlockPos,
    },
    StarMap,
    SurfaceMap,
    TerrainScanner,
    WeatherForecast,
}

#[derive(Resource, Deref, DerefMut, Default)]
pub struct GameSettings(pub voxorb_core::voyage::Settings);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PauseTab {
    #[default]
    Game,
    Graphics,
    Audio,
    Map,
    Save,
}

#[derive(Resource)]
pub struct UiState {
    pub modal: ActiveModal,
    pub dressing: crate::ui::DressingRoom,
    pub pause_tab: PauseTab,
    pub craft_grid: [Option<ItemStack>; 9],
    pub held_cursor: Option<ItemStack>,
    pub craft_drag: Option<crate::ui::CraftDrag>,
    pub stack_dialog: Option<crate::ui::StackDialog>,
    pub recipe_category: usize,
    pub recipe_filter: Option<u16>,
    pub library_category: usize,
    pub show_item_library: bool,
    pub scanner_display: Option<(i32, Handle<Image>)>,
    pub library_search: String,
    pub editing_search: bool,
    pub just_grabbed: bool,
    pub sign_lines: [String; 4],
    pub star_map_yaw: f32,
    pub star_map_pitch: f32,
    pub star_map_distance: f32,
    pub star_map_focus: [f64; 3],
    pub star_map_selected_sys: String,
    pub star_map_selected_body: Option<String>,
    pub star_map_orbit_sys: String,
    pub star_map_orbit_view: OrbitViewState,
    pub selected_biome_group: usize,
    pub selected_biome_teleport: String,
    pub selected_archive_surface: String,
    pub confirm_reset_surface: bool,
    pub confirm_hostile_spawn: bool,
    pub status_toast: Option<(String, f32)>,
}

impl UiState {
    pub fn pauses_world(&self) -> bool {
        matches!(
            self.modal,
            ActiveModal::Pause | ActiveModal::BoatPassenger | ActiveModal::Wardrobe
        )
    }
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            modal: ActiveModal::None,
            dressing: default(),
            pause_tab: PauseTab::default(),
            craft_grid: Default::default(),
            held_cursor: None,
            craft_drag: None,
            stack_dialog: None,
            recipe_category: 0,
            recipe_filter: None,
            library_category: 0,
            show_item_library: false,
            scanner_display: None,
            library_search: String::new(),
            editing_search: false,
            just_grabbed: false,
            sign_lines: Default::default(),
            star_map_yaw: 0.62,
            star_map_pitch: 0.44,
            star_map_distance: 48.0,
            star_map_focus: [0.0, 0.0, 0.0],
            star_map_selected_sys: "home".to_string(),
            star_map_selected_body: Some("p2".to_string()),
            star_map_orbit_sys: String::new(),
            star_map_orbit_view: OrbitViewState::reset(),
            selected_biome_group: 0,
            selected_biome_teleport: String::new(),
            selected_archive_surface: String::new(),
            confirm_reset_surface: false,
            confirm_hostile_spawn: false,
            status_toast: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SpaceFlightState {
    pub pos: Vec3d,
    pub vel: Vec3d,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub speed: f64,
    pub nearest_body_name: String,
    pub nearest_clearance: f64,
    pub in_local_system: bool,
    pub warning: Option<String>,
    /// Tracks continuous surface chart `(system_id, body_id, x, z)` during approach & launch.
    pub surface_chart: Option<(String, String, f64, f64)>,
    /// Active close-approach body id (when altitude <= APPROACH_ALTITUDE).
    pub close_body_id: Option<String>,
    pub close_altitude: f64,
    /// Preserves smooth vertical ascent direction right after crossing HANDOFF_ALTITUDE upward.
    pub launch_ascent_normal: Option<Vec3d>,
    /// A warp arrival follows only the body's center, leaving its spin visible.
    /// Thrust immediately returns the pilot to normal free flight.
    pub observation_rate: Option<u8>,
}

impl SpaceFlightState {
    pub fn chart_reference(&self, system_id: &str, body_id: &str) -> Option<(f64, f64)> {
        let (sid, bid, x, z) = self.surface_chart.as_ref()?;
        (sid == system_id && bid == body_id).then_some((*x, *z))
    }
}

#[derive(Default)]
struct ApproachJobs {
    body: Option<(String, String)>,
    tasks: HashMap<ChunkKey, Task<voxorb_core::trees::GeneratedChunk>>,
}

#[derive(Resource)]
pub struct GameSession {
    /// Transient action cues, consumed after simulation and UI in the same frame.
    pub sounds: Vec<crate::audio::Cue>,
    pub galaxy: Galaxy,
    pub current_system: StarSystem,
    pub current_body: CelestialBody,
    pub scene: SceneMode,
    pub world: World,
    /// Background pre-warmed terrain world for a planet being approached from outer space.
    pub prewarm_world: Option<(String, String, World)>,
    approach: ApproachJobs,
    pub water_sim: WaterSim,
    pub player: PlayerState,
    pub mobs: MobManager,
    pub drops: DropManager,
    pub falling_trees: Vec<crate::felling::FallingTree>,
    pub boats: Vec<Boat>,
    pub rowing: crate::rowing::Rowing,
    pub perspective: Perspective,
    pub simulation_seconds: f64,
    pub weather_mode: crate::weather::WeatherMode,
    pub weather: crate::weather::Conditions,
    pub cyclone_basins: crate::weather::cyclones::Basins,
    pub sim_ms: u64,
    pub sun_dir: Vec3d,
    pub sun_factor: f32,
    pub eclipse_coverage: f64,
    pub eclipse_label: Option<&'static str>,
    pub ray_hit: Option<RayHit>,
    pub space: SpaceFlightState,
    pub waypoint: Option<WaypointSave>,
    pub store: VoyageStore,
    pub save_path: PathBuf,
    // The rendered star system changes in flight. The resident voxel world still
    // belongs to the last actual surface until a different world is adopted.
    surface_id: (String, String),
    pub save_pending: bool,
    pub manual_save: bool,
    pub autosave_timer: f32,
    pub last_space_tap: f32,
    pub elapsed_secs: f32,
    pub chunk_entities: HashMap<ChunkKey, Vec<Entity>>,
    pub needs_full_chunk_clear: bool,
}

impl GameSession {
    // Solar phase zero is 06:00 on the local clock.
    const SOLAR_START_HOUR: u32 = 6;

    pub fn bootstrap(opts: &crate::launch::Launch) -> Result<(Self, GameSettings), String> {
        let new_store = || VoyageStore::new(opts.seed.unwrap_or(12345));
        let mut store = if opts.debug {
            // A test run must never inherit a previous galaxy's generator or edits.
            new_store()
        } else {
            match VoyageStore::load_from_file(&opts.save) {
                Ok(store) => store,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => new_store(),
                Err(e) => {
                    return Err(format!(
                        "无法读取存档 {}，未修改原文件。{e}",
                        opts.save.display()
                    ))
                }
            }
        };
        let seed = opts.seed.unwrap_or(store.latest_seed);
        let gs = store.galaxies.entry(seed.to_string()).or_default();
        let mut galaxy = Galaxy::with_generation(seed, gs.generation);
        let (current_system, current_body) = opts.destination(&mut galaxy, Some(&gs.current))?;
        let save_path = if opts.debug {
            opts.new_debug_save()
                .map_err(|e| format!("无法创建调试存档目录。{e}"))?
        } else {
            opts.save.clone()
        };
        let (sim_secs, waypoint) = (gs.simulation_seconds, gs.waypoint.clone());
        let surface_id = (current_system.id.clone(), current_body.id.clone());
        let skey = VoyageStore::surface_key(&surface_id.0, &surface_id.1);
        let saved = gs.surfaces.get(&skey);
        let mut world = Self::load_world(&current_body, saved);
        let boats = saved.map(|ss| ss.boats.clone()).unwrap_or_default();
        let sp = world.find_spawn();
        let mut player = PlayerState::new([sp.0, sp.1, sp.2]);
        player.yaw = world.spawn_heading(player.spawn);
        let mut settings = GameSettings::default();
        let mut drops = DropManager::new();
        if let Some(tr) = &gs.traveler {
            tr.restore(&mut player);
            settings.0 = tr.settings.clone();
            settings.clamp_ranges();
        }
        if let Some(ss) = saved {
            ss.restore_pose(&mut player, current_body.size_blocks);
        }
        if let Some(mode) = opts.mode {
            player.set_mode(mode);
        }
        if let Some(tr) = &gs.traveler {
            for st in &tr.overflow {
                drops.spawn_stack(player.x, player.y + 0.6, player.z, st.clone());
            }
        }
        let (key, _, _) = World::chunk_of(player.x.floor() as i32, player.z.floor() as i32);
        world.ensure_chunk(key.0, key.1);
        let mut mobs = MobManager::new((current_body.seed as u32) ^ 0x55aa_1357);
        mobs.spawn_passive = settings.spawn_passive;
        mobs.spawn_hostile = settings.spawn_hostile;
        if let Some(ss) = saved {
            mobs.restore_fish(&ss.kept_fish);
            mobs.restore_animals(&ss.kept_animals);
            mobs.restore_sheep(&ss.shorn_sheep, sim_secs);
        }
        if settings.spawn_passive {
            mobs.initial_spawn(&world, player.x, player.z);
        }

        let body_pos = space_planet_position(&current_system, &current_body, sim_secs);
        let entry_r = space_planet_entry_radius(&current_body);
        let mut scene = SceneMode::Surface;
        let mut space = SpaceFlightState {
            pos: body_pos.add(Vec3d::new(0.0, entry_r * 2.2, 0.0)),
            vel: Vec3d::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            speed: 0.0,
            nearest_body_name: current_body.name.clone(),
            nearest_clearance: entry_r,
            in_local_system: true,
            warning: None,
            surface_chart: None,
            close_body_id: None,
            close_altitude: f64::INFINITY,
            launch_ascent_normal: None,
            observation_rate: None,
        };
        if let Some(fl) = gs
            .current
            .flight
            .as_ref()
            .filter(|_| !opts.has_destination())
        {
            scene = SceneMode::Space;
            space.pos = Vec3d::new(fl.x, fl.y, fl.z);
            space.yaw = fl.yaw;
            space.pitch = fl.pitch;
            space.roll = fl.roll;
            space.surface_chart = fl
                .surface_chart
                .as_ref()
                .map(|c| (c.system_id.clone(), c.body_id.clone(), c.x, c.z));
        }
        let mut session = Self {
            sounds: Vec::new(),
            galaxy,
            current_system,
            current_body,
            scene,
            cyclone_basins: crate::weather::cyclones::Basins::survey(&world.terrain),
            world,
            prewarm_world: None,
            approach: default(),
            water_sim: WaterSim::new(),
            player,
            mobs,
            drops,
            falling_trees: Vec::new(),
            boats,
            rowing: default(),
            perspective: Perspective::First,
            simulation_seconds: sim_secs,
            weather_mode: default(),
            weather: default(),
            sim_ms: 0,
            sun_dir: Vec3d::new(0.4, 0.85, 0.2).normalize(),
            sun_factor: 1.0,
            eclipse_coverage: 0.0,
            eclipse_label: None,
            ray_hit: None,
            space,
            waypoint,
            store,
            save_path,
            surface_id,
            save_pending: false,
            manual_save: false,
            autosave_timer: 0.0,
            last_space_tap: -10.0,
            elapsed_secs: 0.0,
            chunk_entities: HashMap::new(),
            needs_full_chunk_clear: false,
        };
        if scene == SceneMode::Surface {
            session.record_region_visit();
        }
        session.update_astronomy();
        if opts.debug {
            settings.show_f3 = true;
            session
                .save(&settings, &UiState::default())
                .map_err(|e| format!("无法初始化调试存档 {}。{e}", session.save_path.display()))?;
        }
        Ok((session, settings))
    }

    fn load_world(body: &CelestialBody, saved: Option<&SurfaceSave>) -> World {
        let mut world = World::new(PlanetTerrain::new(
            body.seed,
            body.config,
            Some(body.size_blocks),
        ));
        if let Some(ss) = saved {
            ss.restore_world(&mut world);
        }
        world
    }

    pub(crate) fn owns_surface(&self, system: &StarSystem, body: &CelestialBody) -> bool {
        self.surface_id.0 == system.id && self.surface_id.1 == body.id
    }

    pub fn record_region_visit(&mut self) {
        self.world.record_region_visit(self.player.x, self.player.z);
    }

    /// Teleports to the safe landing spot nearest the canonical surface cell.
    /// Returns the landing position in blocks.
    pub fn teleport_to_surface(&mut self, wx: i32, wz: i32) -> (f32, f32, f32) {
        let (wx, wz) = self.world.canonical_xz(wx, wz);
        let (lx, ly, lz) = self.world.find_teleport_landing(wx, wz);
        self.player.x = lx;
        self.player.y = ly;
        self.player.z = lz;
        self.player.vx = 0.0;
        self.player.vy = 0.0;
        self.player.vz = 0.0;
        self.player.air = self.player.air_max;
        self.player.eye_in_water = false;
        self.player.eye_in_lava = false;
        self.player.feet_in_water = false;
        self.player.feet_in_lava = false;
        self.player.mounted_boat = None;
        self.player.mining_target = None;
        self.player.mining_progress = 0.0;
        self.save_pending = true;
        self.record_region_visit();
        (lx, ly, lz)
    }

    pub fn set_surface_marker(&mut self, marker: Option<SurfaceMarker>) {
        self.world.map_marker = marker.map(|marker| {
            let (x, z) = self.world.canonical_xz(marker.x, marker.z);
            SurfaceMarker { x, z }
        });
        self.save_pending = true;
    }

    fn longitude_x(&self) -> f64 {
        // Crossing a pole shifts the physical longitude by half a turn.
        surface_point(
            self.player.x as f64,
            self.player.z as f64,
            self.current_body.size_blocks as f64,
        )
        .x
    }

    pub fn local_time(&self) -> (u32, u32) {
        self.time_at_longitude(self.simulation_seconds, self.longitude_x())
    }

    pub fn time_at_longitude(&self, seconds: f64, longitude: f64) -> (u32, u32) {
        let phase = solar_time_of_day(&self.current_system, &self.current_body, seconds, longitude);
        // Allow for roundoff at minute boundaries after a clock adjustment.
        let minutes = (phase * 1440.0 + 1e-7) as u32;
        ((Self::SOLAR_START_HOUR + minutes / 60) % 24, minutes % 60)
    }

    pub fn set_local_hour(&mut self, hour: u32) {
        if self.scene != SceneMode::Surface {
            return;
        }
        let phase = ((hour + 24 - Self::SOLAR_START_HOUR) % 24) as f64 / 24.0;
        self.simulation_seconds = seconds_for_solar_time(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
            self.longitude_x(),
            phase,
        );
        self.update_astronomy();
        self.save_pending = true;
    }

    pub fn update_astronomy(&mut self) {
        let star_pos = space_system_position(&self.current_system);
        let body_pos = space_planet_position(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        // Compute eclipse from sibling bodies / moons
        let sun_r = space_system_radius(&self.current_system);
        let orient = body_orientation(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        let observer = surface_to_space(
            &self.current_body,
            body_pos,
            Pose {
                x: self.player.x as f64,
                y: self.player.eye_y(),
                z: self.player.z as f64,
                yaw: 0.0,
                pitch: 0.0,
                roll: 0.0,
            },
            Some(orient),
        );
        let obs_v = Vec3d::new(observer.x, observer.y, observer.z);
        // Use the same eye-to-star ray as the orbital camera and eclipse tests.
        self.sun_dir = surface_sun_direction(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
            self.player.x as f64,
            self.player.z as f64,
            Some((obs_v, star_pos)),
        );

        let mut occluders = Vec::new();
        for b in self.current_system.bodies() {
            if b.id == self.current_body.id {
                continue;
            }
            let pos = space_planet_position(&self.current_system, b, self.simulation_seconds);
            occluders.push(Occluder {
                body_id: b.id.clone(),
                position: pos,
                radius: space_planet_radius(b),
            });
        }
        let ec = eclipse_coverage(obs_v, star_pos, sun_r, &occluders);
        self.eclipse_coverage = ec.coverage;
        self.eclipse_label = eclipse_label(&ec);

        let elev = self.sun_dir.y as f32;
        let day = ((elev + 0.15) / 0.45).clamp(0.14, 1.0);
        let eclipse_dim = 1.0
            - ec.coverage as f32
                * 0.85
                * voxorb_core::planet_frame::smooth_band(self.sun_dir.y, -0.02, 0.10) as f32;
        self.sun_factor = (day * eclipse_dim).clamp(0.12, 1.0);
    }

    /// Keeps the orbital SpaceCamera pose perfectly synchronized with the surface player's eye
    /// during high-altitude atmospheric descent/ascent so both layers align pixel-for-pixel.
    pub fn sync_surface_orbit_view(&mut self) {
        let center = space_planet_position(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        let orient = body_orientation(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        let pose = surface_to_space(
            &self.current_body,
            center,
            Pose {
                x: self.player.x as f64,
                y: self.player.eye_y(),
                z: self.player.z as f64,
                yaw: self.player.yaw as f64,
                pitch: self.player.pitch as f64,
                roll: self.player.roll as f64,
            },
            Some(orient),
        );
        self.space.pos = Vec3d::new(pose.x, pose.y, pose.z);
        self.space.yaw = pose.yaw;
        self.space.pitch = pose.pitch;
        self.space.roll = pose.roll;
        self.space.in_local_system = true;
        self.space.nearest_body_name = self.current_body.name.clone();
        self.space.close_body_id = Some(self.current_body.id.clone());
        self.space.close_altitude = self.player.y as f64;
        self.space.surface_chart = Some((
            self.current_system.id.clone(),
            self.current_body.id.clone(),
            self.player.x as f64,
            self.player.z as f64,
        ));
    }

    /// Transitions seamlessly from Surface into Space orbit preserving exact camera position & angle.
    pub fn launch_to_space(&mut self) {
        self.stage_departure();
        let center = space_planet_position(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        let orient = body_orientation(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        // If launched naturally by flying up across HANDOFF_ALTITUDE, keep exact continuous altitude;
        // if triggered from Star Map while on the ground, place just outside the handoff boundary.
        let natural_ascent = self.player.y as f64 >= HANDOFF_ALTITUDE - 4.0;
        let launch_y = if natural_ascent {
            self.player.eye_y()
        } else {
            HANDOFF_ALTITUDE + SURFACE_EYE + 18.0
        };
        let pose = surface_to_space(
            &self.current_body,
            center,
            Pose {
                x: self.player.x as f64,
                y: launch_y,
                z: self.player.z as f64,
                yaw: self.player.yaw as f64,
                pitch: self.player.pitch as f64,
                roll: self.player.roll as f64,
            },
            Some(orient),
        );
        self.space.pos = Vec3d::new(pose.x, pose.y, pose.z);
        self.space.yaw = pose.yaw;
        self.space.pitch = pose.pitch;
        self.space.roll = pose.roll;
        self.space.in_local_system = true;
        self.space.close_body_id = Some(self.current_body.id.clone());
        self.space.close_altitude = launch_y - SURFACE_EYE;
        self.space.nearest_clearance =
            (self.space.pos - center).length() - space_planet_entry_radius(&self.current_body);
        self.space.surface_chart = Some((
            self.current_system.id.clone(),
            self.current_body.id.clone(),
            self.player.x as f64,
            self.player.z as f64,
        ));
        self.space.observation_rate = None;
        self.space.launch_ascent_normal = if natural_ascent {
            Some(self.space.pos.sub(center).normalize())
        } else {
            None
        };
        self.scene = SceneMode::Space;
    }

    /// Pre-generates chunks on a target body while approaching from space (`altitude <= APPROACH_ALTITUDE`)
    /// so that crossing `HANDOFF_ALTITUDE` already has solid voxel terrain underneath.
    pub fn prewarm_approach_terrain(
        &mut self,
        system: &StarSystem,
        body: &CelestialBody,
        entry_x: f64,
        entry_z: f64,
    ) {
        let Some(pool) = AsyncComputeTaskPool::try_get() else {
            return;
        };
        let same_current = self.owns_surface(system, body);
        if self
            .approach
            .body
            .as_ref()
            .is_none_or(|(sid, bid)| sid != &system.id || bid != &body.id)
        {
            self.approach.tasks.clear();
            self.approach.body = Some((system.id.clone(), body.id.clone()));
        }
        let target_world: &mut World = if same_current {
            &mut self.world
        } else {
            let needs_new = self
                .prewarm_world
                .as_ref()
                .map(|(sid, bid, _)| sid != &system.id || bid != &body.id)
                .unwrap_or(true);
            if needs_new {
                let skey = VoyageStore::surface_key(&system.id, &body.id);
                let saved = self.store.galaxies[&self.galaxy.seed.to_string()]
                    .surfaces
                    .get(&skey);
                let w = Self::load_world(body, saved);
                self.prewarm_world = Some((system.id.clone(), body.id.clone(), w));
            }
            &mut self.prewarm_world.as_mut().unwrap().2
        };

        let pcx = (entry_x.floor() as i32).div_euclid(voxorb_core::terrain_common::CHUNK);
        let pcz = (entry_z.floor() as i32).div_euclid(voxorb_core::terrain_common::CHUNK);
        let r = 3;
        let mut missing = Vec::new();
        for dz in -r..=r {
            for dx in -r..=r {
                let k = target_world.chunk_key(pcx + dx, pcz + dz);
                if !target_world.chunks.contains_key(&k) {
                    missing.push((dx * dx + dz * dz, k));
                }
            }
        }
        // Only integrate completed work. A fast tangential pass must not
        // build an unbounded trail of chunks or wait on obsolete predictions.
        let tasks = &mut self.approach.tasks;
        tasks.retain(|key, _| missing.iter().any(|(_, k)| k == key));
        if target_world.chunks.len() > 144 {
            target_world.evict_far_chunks(pcx, pcz, 5);
        }
        missing.sort_unstable();
        let mut integrated = 0;
        for (_, key) in missing {
            if let Some(task) = tasks.get_mut(&key) {
                if let Some(data) = block_on(poll_once(task)) {
                    tasks.remove(&key);
                    target_world.insert_generated_chunk(key, data);
                    integrated += 1;
                    if integrated >= 2 {
                        break;
                    }
                }
            } else if tasks.len() < 6 {
                let terrain = target_world.terrain.clone();
                tasks.insert(
                    key,
                    pool.spawn(async move { terrain.generate_chunk(key.0, key.1) }),
                );
            }
        }
        target_world.relight_dirty();
    }

    /// Seamlessly hands off from Space flight into Surface flight at the exact orbital entry pose,
    /// adopting any pre-warmed terrain world without teleportation or camera jump.
    pub fn enter_atmosphere_seamless(
        &mut self,
        system: StarSystem,
        body: CelestialBody,
        entry: Pose,
    ) {
        if let Some(wp) = &self.waypoint {
            if wp.system_id == system.id && (wp.planet_id.is_empty() || wp.planet_id == body.id) {
                self.waypoint = None;
            }
        }

        if !self.owns_surface(&system, &body) {
            self.change_world(system, body);
        } else {
            self.current_system = system;
            self.current_body = body;
            self.prewarm_world = None;
        }
        self.save_pending = true;
        self.player.x = entry.x as f32;
        self.player.z = entry.z as f32;
        self.player.y = entry.y.min(HANDOFF_ALTITUDE - 0.05) as f32;
        self.player.yaw = entry.yaw as f32;
        self.player.pitch = entry.pitch as f32;
        self.player.roll = entry.roll as f32;
        self.player.vx = 0.0;
        self.player.vy = 0.0;
        self.player.vz = 0.0;
        self.player.restore_stance(Stance::Standing);
        self.player.flying = true;
        self.player.auto_land = self.player.mode == GameMode::Survival;

        self.approach = default();
        self.space.observation_rate = None;
        self.scene = SceneMode::Surface;
        self.record_region_visit();
        self.update_astronomy();
        self.sync_surface_orbit_view();
    }

    /// Atomically switch the resident world, all its transient state and its save identity.
    fn change_world(&mut self, system: StarSystem, body: CelestialBody) {
        let key = VoyageStore::surface_key(&system.id, &body.id);
        let saved = self.store.galaxies[&self.galaxy.seed.to_string()]
            .surfaces
            .get(&key);
        let prewarmed = self
            .prewarm_world
            .take()
            .and_then(|(sid, bid, w)| (sid == system.id && bid == body.id).then_some(w));
        self.world = prewarmed.unwrap_or_else(|| Self::load_world(&body, saved));
        self.cyclone_basins = crate::weather::cyclones::Basins::survey(&self.world.terrain);
        self.boats = saved.map(|ss| ss.boats.clone()).unwrap_or_default();
        self.surface_id = (system.id.clone(), body.id.clone());
        self.current_system = system;
        self.current_body = body;
        self.water_sim = WaterSim::new();
        self.drops = DropManager::new();
        self.falling_trees.clear();
        self.needs_full_chunk_clear = true;
        self.ray_hit = None;
        let sp = self.world.find_spawn();
        let (passive, hostile) = (self.mobs.spawn_passive, self.mobs.spawn_hostile);
        self.mobs = MobManager::new((self.current_body.seed as u32) ^ 0x55aa_1357);
        self.mobs.spawn_passive = passive;
        self.mobs.spawn_hostile = hostile;
        let p = &mut self.player;
        p.spawn = [sp.0, sp.1, sp.2];
        [p.x, p.y, p.z] = p.spawn;
        p.yaw = self.world.spawn_heading(p.spawn);
        p.pitch = 0.0;
        [p.vx, p.vy, p.vz] = [0.0; 3];
        p.roll = 0.0;
        p.flying = p.mode == GameMode::Spectator;
        p.auto_land = false;
        p.mounted_boat = None;
        p.restore_stance(Stance::Standing);
        p.cancel_mining();
        p.on_ground = false;
        if let Some(ss) = saved {
            self.mobs.restore_fish(&ss.kept_fish);
            self.mobs.restore_animals(&ss.kept_animals);
            self.mobs
                .restore_sheep(&ss.shorn_sheep, self.simulation_seconds);
            ss.restore_pose(p, self.current_body.size_blocks);
            if p.y as f64 >= HANDOFF_ALTITUDE {
                p.y = (HANDOFF_ALTITUDE - 2.0) as f32;
                p.flying = true;
                p.auto_land = p.mode == GameMode::Survival;
            }
        }
        let (key, _, _) = World::chunk_of(p.x.floor() as i32, p.z.floor() as i32);
        self.world.ensure_chunk(key.0, key.1);
        if passive {
            self.mobs.initial_spawn(&self.world, p.x, p.z);
        }
    }

    pub fn land_on_body(&mut self, system: StarSystem, body: CelestialBody) {
        self.stage_departure();
        self.prewarm_world = None;
        self.change_world(system, body);
        self.approach = default();
        self.space.observation_rate = None;
        self.scene = SceneMode::Surface;
        self.record_region_visit();
        self.update_astronomy();
    }

    pub fn warp_to_orbit(&mut self, system: StarSystem, body: CelestialBody) {
        self.stage_departure();
        self.prewarm_world = None;
        self.current_system = system;
        self.current_body = body;
        let center = space_planet_position(
            &self.current_system,
            &self.current_body,
            self.simulation_seconds,
        );
        let entry_r = space_planet_entry_radius(&self.current_body);
        // Start above the lit hemisphere with the terminator in frame. A
        // fixed galaxy +Z offset can put a dark planet directly against the star.
        let pole = body_spin_axis(&self.current_system, &self.current_body);
        let sun = (space_system_position(&self.current_system) - center).normalize();
        let side = pole.cross(sun).normalize();
        let view = (sun.scale(0.68) + side.scale(0.73) + pole.scale(0.18)).normalize();
        self.space.pos = center + view.scale(entry_r * 2.4);
        self.space.vel = Vec3d::ZERO;
        let heading = vector_heading(center.sub(self.space.pos));
        self.space.yaw = heading.0;
        self.space.pitch = heading.1;
        self.space.roll = 0.0;
        self.space.in_local_system = true;
        self.space.warning = None;
        self.space.surface_chart = None;
        self.space.close_body_id = None;
        self.space.close_altitude = f64::INFINITY;
        self.space.launch_ascent_normal = None;
        self.approach = default();
        self.space.observation_rate = Some(1);
        self.space.nearest_body_name = self.current_body.name.clone();
        self.space.nearest_clearance = (self.space.pos - center).length() - entry_r;
        self.space.speed = 0.;
        self.scene = SceneMode::Space;
    }

    /// Sets (or clears) a waypoint, and when in Space mode, aims the ship smoothly toward the target.
    pub fn set_waypoint_and_aim(&mut self, system_id: Option<String>, planet_id: Option<String>) {
        let Some(sid) = system_id else {
            self.waypoint = None;
            return;
        };
        let pid = planet_id.unwrap_or_default();
        self.waypoint = Some(WaypointSave {
            system_id: sid.clone(),
            planet_id: pid.clone(),
        });
        if self.scene == SceneMode::Space {
            if let Some(sys) = self.galaxy.get_system(&sid) {
                let target_pos = if !pid.is_empty() {
                    sys.find_body(&pid)
                        .map(|b| space_planet_position(&sys, b, self.simulation_seconds))
                        .unwrap_or_else(|| space_system_position(&sys))
                } else {
                    space_system_position(&sys)
                };
                let delta = target_pos.sub(self.space.pos);
                if delta.length() > 1e-4 {
                    let (yaw, pitch) = vector_heading(delta);
                    self.space.yaw = yaw;
                    self.space.pitch = pitch;
                }
            }
        }
    }

    pub fn reset_current_surface(&mut self) {
        if self.scene != SceneMode::Surface {
            return;
        }
        let key = VoyageStore::surface_key(&self.surface_id.0, &self.surface_id.1);
        self.store
            .galaxies
            .get_mut(&self.galaxy.seed.to_string())
            .unwrap()
            .surfaces
            .remove(&key);
        self.prewarm_world = None;
        self.change_world(self.current_system.clone(), self.current_body.clone());
        self.record_region_visit();
        self.update_astronomy();
        self.save_pending = true;
    }

    fn record_surface(&mut self) {
        if self.scene == SceneMode::Surface {
            let key = VoyageStore::surface_key(&self.surface_id.0, &self.surface_id.1);
            let mut saved = SurfaceSave::capture(
                &self.world,
                &self.boats,
                &self.player,
                self.simulation_seconds,
            );
            saved.kept_fish = self.mobs.kept_fish();
            saved.kept_animals = self.mobs.kept_animals();
            saved.shorn_sheep = self.mobs.shorn_sheep();
            self.store
                .galaxies
                .get_mut(&self.galaxy.seed.to_string())
                .unwrap()
                .surfaces
                .insert(key, saved);
        }
    }

    fn stage_departure(&mut self) {
        self.record_surface();
        self.player.mounted_boat = None;
        self.save_pending = true;
    }

    pub fn save(&mut self, settings: &GameSettings, ui: &UiState) -> std::io::Result<()> {
        self.record_surface();
        let mut traveler = TravelerSave::capture(
            &self.player,
            settings,
            ui.craft_grid.iter().flatten().chain(ui.held_cursor.iter()),
        );
        // The cut is already in the terrain snapshot. If this save is
        // resumed mid-fall, release its pending stacks beside the traveler.
        traveler.overflow.extend(
            self.falling_trees
                .iter()
                .flat_map(|tree| tree.pending_loot()),
        );
        let flight =
            (self.scene == SceneMode::Space).then(|| FlightCheckpoint {
                x: self.space.pos.x,
                y: self.space.pos.y,
                z: self.space.pos.z,
                yaw: self.space.yaw,
                pitch: self.space.pitch,
                roll: self.space.roll,
                surface_chart: self.space.surface_chart.as_ref().map(|(sid, bid, x, z)| {
                    SurfaceChart {
                        system_id: sid.clone(),
                        body_id: bid.clone(),
                        x: *x,
                        z: *z,
                    }
                }),
                target_system_id: self.waypoint.as_ref().map(|w| w.system_id.clone()),
                target_body_id: self
                    .waypoint
                    .as_ref()
                    .map(|w| w.planet_id.clone())
                    .filter(|id| !id.is_empty()),
            });
        let gs = self
            .store
            .galaxies
            .entry(self.galaxy.seed.to_string())
            .or_default();
        gs.simulation_seconds = self.simulation_seconds;
        gs.current = CurrentLocation {
            system_id: self.surface_id.0.clone(),
            body_id: self.surface_id.1.clone(),
            flight,
        };
        gs.waypoint = self.waypoint.clone();
        gs.traveler = Some(traveler);
        self.store.latest_seed = self.galaxy.seed;
        self.store.save_to_file(&self.save_path)
    }
}
