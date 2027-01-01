//! Import the JSON value of localStorage["mineweb_voyages_v1"].
//! A web surface stores metadata by chunk, arrays for chests, and multiline strings for signs.
use super::{surface::chunk_cell, *};
use serde::Deserializer;

pub(super) fn optional_id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(d).map(Option::unwrap_or_default)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebStore {
    v: u32,
    latest_seed: Option<i32>,
    galaxies: HashMap<String, WebRegion>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WebRegion {
    revision: u64,
    #[serde(default)]
    simulation_seconds: f64,
    current: CurrentLocation,
    waypoint: Option<WaypointSave>,
    traveler: Option<WebTraveler>,
    #[serde(default)]
    surfaces: HashMap<String, WebSurface>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct WebSurface {
    time: f64,
    edits: HashMap<String, HashMap<String, u8>>,
    meta: HashMap<String, HashMap<String, u8>>,
    containers: HashMap<String, Vec<Option<ItemStack>>>,
    signs: HashMap<String, String>,
    boats: Vec<Boat>,
    persistent_leaves: Vec<String>,
    player: Option<SurfacePlayerPose>,
}

impl From<WebSurface> for SurfaceSave {
    fn from(raw: WebSurface) -> Self {
        let mut meta = HashMap::new();
        for (key, cells) in raw.meta {
            for (cell, m) in cells {
                if let Some((x, y, z)) = chunk_cell(&key, &cell) {
                    meta.insert(format!("{x},{y},{z}"), m);
                }
            }
        }
        Self {
            time: raw.time,
            region_visits: Default::default(),
            edits: raw.edits,
            meta,
            containers: raw
                .containers
                .into_iter()
                .map(|(k, slots)| (k, Container { slots }))
                .collect(),
            signs: raw
                .signs
                .into_iter()
                .map(|(k, s)| {
                    let mut lines = s.lines();
                    (
                        k,
                        std::array::from_fn(|_| lines.next().unwrap_or_default().to_owned()),
                    )
                })
                .collect(),
            boats: raw.boats,
            kept_fish: Vec::new(),
            kept_animals: Vec::new(),
            shorn_sheep: Vec::new(),
            persistent_leaves: raw.persistent_leaves,
            planted: Vec::new(),
            growing: Vec::new(),
            bone_meal_uses: 0,
            forest: Vec::new(),
            player: raw.player,
            map_marker: None,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct WebTraveler {
    inventory: Vec<Option<ItemStack>>,
    armor: Vec<Option<ItemStack>>,
    player: WebPlayer,
    settings: WebSettings,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct WebPlayer {
    hp: Option<i32>,
    air: Option<f32>,
    gamemode: GameMode,
    slot_index: usize,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct WebSettings {
    render_dist: Option<i32>,
    fov: Option<f32>,
    sensitivity: Option<f32>,
    smooth_lighting: Option<bool>,
    sun_shadows: Option<bool>,
    brightness: Option<f32>,
    minimap: Option<bool>,
    map_zoom: Option<u8>,
    map_markers: Option<bool>,
    passive_spawn: Option<bool>,
    hostile_spawn: Option<bool>,
}

impl From<WebTraveler> for TravelerSave {
    fn from(raw: WebTraveler) -> Self {
        let opts = raw.settings;
        let defaults = Settings::default();
        let mut settings = Settings {
            render_distance: opts.render_dist.unwrap_or(defaults.render_distance),
            fov_deg: opts.fov.unwrap_or(defaults.fov_deg),
            mouse_sensitivity: opts.sensitivity.unwrap_or(1.0) * defaults.mouse_sensitivity,
            smooth_lighting: opts.smooth_lighting.unwrap_or(defaults.smooth_lighting),
            sun_shadows: opts.sun_shadows.unwrap_or(defaults.sun_shadows),
            brightness: opts.brightness.unwrap_or(0.5) * 2.0,
            show_minimap: opts.minimap.unwrap_or(defaults.show_minimap),
            minimap_zoom: opts.map_zoom.unwrap_or(defaults.minimap_zoom),
            show_map_markers: opts.map_markers.unwrap_or(defaults.show_map_markers),
            spawn_passive: opts.passive_spawn.unwrap_or(defaults.spawn_passive),
            spawn_hostile: opts.hostile_spawn.unwrap_or(defaults.spawn_hostile),
            ..defaults
        };
        settings.clamp_ranges();
        Self {
            wardrobe: Default::default(),
            inventory: raw.inventory,
            armor: std::array::from_fn(|i| raw.armor.get(i).cloned().flatten()),
            hp: raw.player.hp.unwrap_or(20),
            air: raw.player.air.unwrap_or(15.0),
            gamemode: raw.player.gamemode,
            selected_slot: raw.player.slot_index,
            settings,
            overflow: vec![],
        }
    }
}

impl VoyageStore {
    pub fn from_web_json(data: &[u8]) -> io::Result<Self> {
        let raw: WebStore =
            serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data))
                .map_err(invalid)?;
        if raw.v != 1 || raw.galaxies.is_empty() {
            return Err(invalid("需要非空的 mineweb_voyages_v1 网页存档"));
        }
        let mut galaxies = HashMap::new();
        for (key, g) in raw.galaxies {
            let seed = key.parse::<i32>().map_err(invalid)?;
            if g.revision == 0 || g.simulation_seconds < 0.0 || !g.simulation_seconds.is_finite() {
                return Err(invalid(format!("星区 {key} 的版本或时间无效")));
            }
            galaxies.insert(
                seed.to_string(),
                GalaxySave {
                    generation: Generation::Legacy,
                    revision: g.revision,
                    simulation_seconds: g.simulation_seconds,
                    current: g.current,
                    waypoint: g.waypoint,
                    traveler: g.traveler.map(Into::into),
                    surfaces: g
                        .surfaces
                        .into_iter()
                        .map(|(id, s)| (id, s.into()))
                        .collect(),
                },
            );
        }
        let latest_seed = raw
            .latest_seed
            .filter(|seed| galaxies.contains_key(&seed.to_string()))
            .or_else(|| galaxies.keys().filter_map(|k| k.parse().ok()).min())
            .ok_or_else(|| invalid("找不到可读的星区"))?;
        Ok(Self {
            v: 1,
            latest_seed,
            galaxies,
        })
    }
}
