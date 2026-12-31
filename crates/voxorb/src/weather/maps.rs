//! Off-screen weather charts. Project a north-up, equidistant map around the
//! observer. The terrain is static, while radar and cloud time advance together.
use super::{conditions_at, cyclones, frozen, Conditions, GameSession, Regime, WeatherMode};
use crate::{
    clouds::{CloudField, CloudImages},
    state::{ActiveModal, GameSettings, UiState},
};
use bevy::{
    asset::load_internal_asset,
    core_pipeline::tonemapping::Tonemapping,
    image::ImageSampler,
    pbr::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
    render::{
        camera::RenderTarget,
        render_asset::RenderAssetUsages,
        render_resource::{
            AsBindGroup, Extent3d, PrimitiveTopology, ShaderRef, TextureDimension, TextureFormat,
            TextureUsages,
        },
        view::{NoFrustumCulling, RenderLayers},
    },
    tasks::{block_on, poll_once, AsyncComputeTaskPool, Task},
};
use bevy_egui::{egui, EguiUserTextures};
use voxorb_core::{
    eclipse::Vec3d,
    galaxy::CelestialBody,
    planet_frame::{surface_coordinates, surface_frame},
    planets::PlanetTerrain,
    space_terrain::column_rgb,
    surface_topology::surface_point,
};

const SHADER: Handle<Shader> = Handle::weak_from_u128(0xf5ac_7913_ab27_4bca_a70d_e936_3886_56b1);
const LAYER: usize = 6;
pub const ASPECT: f32 = 1.6;
const WIDTH: usize = 257;
const HEIGHT: usize = 161;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    #[default]
    Forecast,
    Satellite,
    Radar,
}

#[derive(Default, Resource)]
pub struct MapView {
    pub layer: Layer,
    pub zoom: usize,
    pub time: f64,
    pub texture: Option<egui::TextureId>,
}

impl MapView {
    pub fn span(&self, size: i32) -> f32 {
        let size = size as f32;
        match self.zoom {
            0 => size * 0.92,
            1 => size * 0.28,
            _ => (size * 0.07).min(4096.),
        }
    }

    fn chart(&self, game: &GameSession) -> Chart {
        let size = game.current_body.size_blocks;
        let p = &game.player;
        Chart {
            seed: game.current_body.seed,
            size,
            origin: Vec2::new(p.x, p.z),
            span: self.span(size),
        }
    }

    pub fn inspect(&self, game: &GameSession, uv: Vec2) -> (IVec2, Conditions) {
        let chart = self.chart(game);
        let n = chart.normal(chart.basis(), uv);
        let pos = chart.position(n, uv);
        let storms = game
            .cyclone_basins
            .at(&game.current_body, self.time, game.weather_mode);
        let c = conditions_at(
            &game.current_body,
            self.time,
            n,
            game.weather_mode,
            &storms,
            || frozen(&game.world.terrain.column_at(pos.x, pos.y)),
        );
        (pos, c)
    }

    pub fn storm_centers(
        &self,
        game: &GameSession,
    ) -> impl Iterator<Item = (Vec2, cyclones::Cyclone)> {
        let chart = self.chart(game);
        game.cyclone_basins
            .at(&game.current_body, self.time, game.weather_mode)
            .into_iter()
            .filter(|c| c.strength > 0.26)
            .filter_map(move |c| {
                let pos = chart.position(c.center, Vec2::ZERO);
                let uv = chart.project(pos.x as f32, pos.y as f32)?;
                Some((uv, c))
            })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Chart {
    seed: i32,
    size: i32,
    origin: Vec2,
    span: f32,
}

impl Chart {
    pub(crate) fn new(seed: i32, size: i32, origin: Vec2, span: f32) -> Self {
        Self {
            seed,
            size,
            origin,
            span,
        }
    }

    pub(crate) fn covers(self, next: Self) -> bool {
        // Movement from residual velocity must not restart a long survey
        // each frame. Recentre once the displacement reaches one output pixel.
        self.seed == next.seed
            && self.size == next.size
            && self.span == next.span
            && self.origin.distance(next.origin) < self.span / 800.
    }

    pub(crate) fn basis(self) -> Mat3 {
        let size = self.size as f64;
        let pos = surface_point(self.origin.x as f64, self.origin.y as f64, size);
        let f = surface_frame(pos.x, pos.z, size, None);
        let vec = |v: Vec3d| Vec3::new(v.x as f32, v.y as f32, v.z as f32);
        Mat3::from_cols(vec(f.east), vec(f.normal), vec(f.south))
    }

    fn angle(self) -> f32 {
        self.span * std::f32::consts::PI / self.size as f32
    }

    // Same azimuthal projection as weather_map.wgsl, including over a pole.
    pub(crate) fn normal(self, basis: Mat3, uv: Vec2) -> Vec3 {
        let d = (uv - 0.5) * Vec2::new(1., 1. / ASPECT) * self.angle();
        let a = d.length();
        let dir = d.normalize_or_zero() * a.sin();
        basis * Vec3::new(dir.x, a.cos(), dir.y)
    }

    pub(crate) fn position(self, n: Vec3, uv: Vec2) -> IVec2 {
        if uv == Vec2::splat(0.5) {
            return self.origin.floor().as_ivec2();
        }
        let (x, z) = surface_coordinates(
            Vec3d::new(n.x as f64, n.y as f64, n.z as f64),
            self.size as f64,
            None,
        );
        IVec2::new(x.floor() as i32, z.floor() as i32)
    }

    /// Projects a world point onto normalized chart coordinates. Returns `None`
    /// for the antipode where the azimuthal projection is undefined.
    pub(crate) fn project(self, wx: f32, wz: f32) -> Option<Vec2> {
        let size = self.size as f64;
        let origin = surface_point(self.origin.x as f64, self.origin.y as f64, size);
        let frame = surface_frame(origin.x, origin.z, size, None);
        let target = surface_point(wx as f64, wz as f64, size);
        let n = surface_frame(target.x, target.z, size, None).normal;
        let east = frame.east.dot(n);
        let up = frame.normal.dot(n);
        let south = frame.south.dot(n);
        let angle = up.clamp(-1.0, 1.0).acos();
        let horiz = east.hypot(south);
        if angle < 1e-6 {
            return Some(Vec2::splat(0.5));
        }
        if horiz < 1e-6 {
            return None;
        }
        let dir = Vec2::new((east / horiz) as f32, (south / horiz) as f32);
        Some(Vec2::splat(0.5) + dir * (angle as f32 / self.angle()) * Vec2::new(1.0, ASPECT))
    }
}

/// Renders the terrain albedo using the same north-up chart projection as the weather map.
pub(crate) fn terrain_chart_image(
    chart: Chart,
    terrain: &PlanetTerrain,
    width: usize,
    height: usize,
) -> egui::ColorImage {
    let basis = chart.basis();
    let mut image = egui::ColorImage::new([width, height], egui::Color32::BLACK);
    let denom_x = width.saturating_sub(1).max(1) as f32;
    let denom_y = height.saturating_sub(1).max(1) as f32;
    for row in 0..height {
        for col in 0..width {
            let uv = Vec2::new(col as f32 / denom_x, row as f32 / denom_y);
            let n = chart.normal(basis, uv);
            let pos = chart.position(n, uv);
            let column = terrain.column_at(pos.x, pos.y);
            let mut rgb = column_rgb(terrain, &column);
            if column.biome_name == "花海" {
                let plant = terrain.meadow_plant(pos.x, pos.y);
                if plant != voxorb_core::block_ids::block::AIR {
                    let color = voxorb_core::blocks::block_def(plant).top_color;
                    for (ground, petal) in rgb.iter_mut().zip(color) {
                        *ground = *ground * 0.45 + f64::from(petal) * 0.55;
                    }
                }
            }
            image.pixels[row * width + col] = egui::Color32::from_rgb(
                rgb[0].round().clamp(0.0, 255.0) as u8,
                rgb[1].round().clamp(0.0, 255.0) as u8,
                rgb[2].round().clamp(0.0, 255.0) as u8,
            );
        }
    }
    image
}

struct Ground {
    image: Image,
    // The regional weather grid samples every other terrain point. Its centre
    // is exactly the player, even in the reflected chart across a pole.
    sites: Vec<(Vec3, bool)>,
}

fn raster(width: usize, height: usize, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::linear();
    image
}

fn survey(chart: Chart, terrain: PlanetTerrain) -> Ground {
    let basis = chart.basis();
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    let mut sites = Vec::new();
    for row in 0..HEIGHT {
        for col in 0..WIDTH {
            let uv = Vec2::new(
                col as f32 / (WIDTH - 1) as f32,
                row as f32 / (HEIGHT - 1) as f32,
            );
            let n = chart.normal(basis, uv);
            let pos = chart.position(n, uv);
            let column = terrain.column_at(pos.x, pos.y);
            let rgb = column_rgb(&terrain, &column);
            pixels.extend(rgb.map(|v| v.round() as u8));
            pixels.push(
                if column.height < column.fluid_level(terrain.config.sea_level) {
                    0
                } else {
                    255
                },
            );
            if col % 2 == 0 && row % 2 == 0 {
                sites.push((n, frozen(&column)));
            }
        }
    }
    // A regional texel can span hundreds of blocks. Low-pass only the
    // albedo and land mask, leaving the climate samples unfiltered.
    if chart.span > 8192. {
        let source = image::RgbaImage::from_raw(WIDTH as u32, HEIGHT as u32, pixels).unwrap();
        pixels = image::imageops::blur(&source, 1.25).into_raw();
    }
    Ground {
        image: raster(WIDTH, HEIGHT, pixels),
        sites,
    }
}

// Two separate channels avoid interpolating directly between a rain and
// a snow intensity code. Zero precipitation stays zero over a dry front.
fn observations(
    sites: &[(Vec3, bool)],
    body: &CelestialBody,
    time: f64,
    mode: WeatherMode,
    storms: &cyclones::Cyclones,
) -> Image {
    let mut data = Vec::with_capacity(sites.len() * 4);
    for &(n, ice) in sites {
        let c = conditions_at(body, time, n, mode, storms, || ice);
        let strength = if c.sky().wet() {
            (255. * c.precipitation).round() as u8
        } else {
            0
        };
        let (rain, snow) = if c.snow { (0, strength) } else { (strength, 0) };
        data.extend([
            rain,
            snow,
            (255. * c.overcast) as u8,
            (255. * c.storm) as u8,
        ]);
    }
    raster(WIDTH.div_ceil(2), HEIGHT.div_ceil(2), data)
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct MapMaterial {
    #[uniform(0)]
    field: CloudField,
    #[uniform(0)]
    view: Vec4,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    noise: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    ground: Handle<Image>,
    #[texture(5)]
    weather: Handle<Image>,
}

impl Material for MapMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

#[derive(Component)]
struct MapCamera {
    material: Handle<MapMaterial>,
    texture: egui::TextureId,
}

pub struct MapPlugin;
impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(
            app,
            SHADER,
            "../shaders/weather_map.wgsl",
            Shader::from_wgsl
        );
        app.init_resource::<MapView>()
            .add_plugins(MaterialPlugin::<MapMaterial>::default())
            .add_systems(Startup, setup)
            .add_systems(Update, update.in_set(crate::SceneSync));
    }
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<MapMaterial>>,
    mut textures: ResMut<EguiUserTextures>,
    clouds: Res<CloudImages>,
) {
    let mut target = Image::new_fill(
        Extent3d {
            width: 800,
            height: 500,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::bevy_default(),
        RenderAssetUsages::default(),
    );
    target.sampler = ImageSampler::linear();
    target.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
    let target = images.add(target);
    let texture = textures.add_image(target.clone());
    let mut triangle = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    triangle.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-1., -1., 0.], [3., -1., 0.], [-1., 3., 0.]],
    );
    let placeholder = images.add(raster(1, 1, vec![0; 4]));
    let material = materials.add(MapMaterial {
        field: default(),
        view: Vec4::ZERO,
        noise: clouds.noise.clone(),
        ground: placeholder.clone(),
        weather: placeholder,
    });
    commands.spawn((
        Mesh3d(meshes.add(triangle)),
        MeshMaterial3d(material.clone()),
        RenderLayers::layer(LAYER),
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: -4,
            target: RenderTarget::Image(target),
            is_active: false,
            ..default()
        },
        Tonemapping::None,
        Msaa::Off,
        RenderLayers::layer(LAYER),
        MapCamera { material, texture },
    ));
}

#[derive(Default)]
struct Cache {
    chart: Option<Chart>,
    task: Option<Task<Ground>>,
    sites: Vec<(Vec3, bool)>,
    last: Option<(Layer, WeatherMode, f64)>,
}

fn update(
    (game, settings, ui): (Res<GameSession>, Res<GameSettings>, Res<UiState>),
    mut view: ResMut<MapView>,
    mut cameras: Query<(&MapCamera, &mut Camera)>,
    mut cache: Local<Cache>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<MapMaterial>>,
) {
    let (map, mut camera) = cameras.single_mut();
    camera.is_active = false;
    if ui.modal != ActiveModal::WeatherForecast || view.layer == Layer::Forecast {
        if cache.chart.is_some() {
            *cache = default();
            view.texture = None;
        }
        return;
    }
    let chart = view.chart(&game);
    if !cache.chart.is_some_and(|c| c.covers(chart)) {
        view.texture = None;
        let terrain = game.world.terrain.clone();
        *cache = Cache {
            chart: Some(chart),
            task: Some(AsyncComputeTaskPool::get().spawn(async move { survey(chart, terrain) })),
            ..default()
        };
    }
    if let Some(task) = &mut cache.task {
        let Some(ground) = block_on(poll_once(task)) else {
            return;
        };
        cache.sites = ground.sites;
        materials.get_mut(&map.material).unwrap().ground = images.add(ground.image);
        cache.task = None;
    }
    let mode = game.weather_mode;
    let time = view.time;
    camera.is_active = true;
    if let Some((layer, previous, last)) = cache.last {
        if layer == view.layer && previous == mode && (time - last).abs() < 0.20 {
            return;
        }
    }
    let body = &game.current_body;
    let basis = chart.basis();
    let storms = game.cyclone_basins.at(body, time, mode);
    let regime = Regime::at(body, time, basis.y_axis, mode).with_cyclones(&storms, basis.y_axis);
    let mut field = CloudField::new(body, &settings, time, 300., regime);
    field.set_cyclones(&storms);
    field.basis *= basis;
    let mat = materials.get_mut(&map.material).unwrap();
    mat.field = field;
    mat.view = Vec4::new(
        chart.angle(),
        chart.span,
        (view.layer == Layer::Radar) as u8 as f32,
        ASPECT,
    );
    mat.weather = images.add(observations(&cache.sites, body, time, mode, &storms));
    view.texture = Some(map.texture);
    cache.last = Some((view.layer, mode, time));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map_projection_preserves_distances_across_poles_and_longitude_wrap() {
        for origin in [
            Vec2::new(76780., 12.),
            Vec2::new(240., -76600.),
            Vec2::new(-260., 79300.),
        ] {
            let chart = Chart {
                seed: 12345,
                size: 153600,
                origin,
                span: 4096.,
            };
            let basis = chart.basis();
            for uv in [Vec2::splat(0.5), Vec2::new(0.5, 0.), Vec2::new(1., 0.5)] {
                let n = chart.normal(basis, uv);
                let pos = chart.position(n, uv);
                let actual =
                    surface_frame(pos.x as f64, pos.y as f64, chart.size as f64, None).normal;
                let actual = Vec3::new(actual.x as f32, actual.y as f32, actual.z as f32);
                assert!(actual.distance(n) < 0.00006);
                let projected = chart.project(pos.x as f32, pos.y as f32).unwrap();
                assert!(
                    projected.distance(uv) < 0.002,
                    "{uv:?} -> {pos:?} -> {projected:?}"
                );
                let d = (uv - 0.5) * Vec2::new(1., 1. / ASPECT) * chart.span;
                let angle = n.cross(basis.y_axis).length().atan2(n.dot(basis.y_axis));
                assert!(
                    (d.length() - angle * chart.size as f32 / std::f32::consts::PI).abs() < 0.1
                );
            }
        }
        let chart = Chart {
            seed: 12345,
            size: 153600,
            origin: Vec2::ZERO,
            span: 4096.,
        };
        assert!(chart.project(0., 0.).unwrap().distance(Vec2::splat(0.5)) < 1e-6);
        assert!(chart.project(-76800., 0.).is_none());
    }
}
