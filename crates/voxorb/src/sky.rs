#![allow(dead_code)] // Bevy 0.15 ShaderType generates unused layout check functions.
//! Surface sky and compositing of the orbital camera. The orbital render target
//! has its own depth buffer; water, leaves, clouds and opaque terrain fade as
//! one resolved layer instead of blending individual triangles.
use crate::{
    clouds::{self, CloudField, CloudImages},
    space_render::{SpaceCamera, ORBITAL_BLEND_START_Y},
    state::{GameSession, GameSettings, SceneMode},
    voxel_render::{sync_camera_and_lighting, MainCamera},
};
use bevy::{
    asset::load_internal_asset,
    core_pipeline::tonemapping::Tonemapping,
    pbr::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
    render::{
        camera::RenderTarget,
        render_asset::RenderAssetUsages,
        render_resource::{
            AsBindGroup, Extent3d, PrimitiveTopology, ShaderRef, ShaderType, TextureDimension,
            TextureFormat, TextureUsages,
        },
        view::{NoFrustumCulling, RenderLayers},
    },
    window::PrimaryWindow,
};
use voxorb_core::{
    eclipse::Vec3d,
    orbits::body_orientation,
    planet_frame::{
        orbit_radius_at_height, orbit_vector_to_surface, smooth_band, space_planet_radius,
        surface_frame, HANDOFF_ALTITUDE,
    },
    space_navigation::{space_planet_position, space_system_position, space_system_radius},
    terrain_common::CHUNK,
};

const SKY: Handle<Shader> = Handle::weak_from_u128(0x60d0_16a2_97a1_46a2_b811_bf37_9312_3241);
const CLOUDS: Handle<Shader> = Handle::weak_from_u128(0xe423_c1e7_03c4_4123_9202_9cd1_870d_f272);
const CLOUD_LAYER: usize = 4;
const SHADOW_LAYER: usize = 5;
pub const FULL_ORBIT: f64 = HANDOFF_ALTITUDE - 16.0;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, SKY, "shaders/sky.wgsl", Shader::from_wgsl);
        load_internal_asset!(app, CLOUDS, "shaders/cloud_view.wgsl", Shader::from_wgsl);
        app.add_plugins(MaterialPlugin::<SkyLayer>::default())
            .add_plugins(MaterialPlugin::<CloudLayer>::default())
            .add_systems(Startup, setup_sky)
            .add_systems(
                Update,
                (update_cloud_view, update_sky)
                    .chain()
                    .after(clouds::OrbitViewSync)
                    .after(sync_camera_and_lighting)
                    .in_set(crate::SceneSync),
            );
    }
}

#[derive(Clone, Copy, Default, ShaderType)]
struct SkyUniforms {
    // Background: linear RGB, cave fade. Overlay: vacuum edge radii in
    // blocks, vacuum background opacity, standard orbital blend.
    sky: Vec4,
    sun: Vec4,
    star: Vec4,
    // xyz direction, w apparent radius. Sorted back to front.
    bodies: [Vec4; 5],
    east: Vec4,
    up: Vec4,
    south: Vec4,
    // orbital layer flag, atmosphere strength, solar visibility, observer horizon
    flags: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct SkyLayer {
    #[uniform(0)]
    params: SkyUniforms,
    #[texture(1)]
    #[sampler(2)]
    orbit: Handle<Image>,
    #[texture(3)]
    clouds: Handle<Image>,
}

impl Material for SkyLayer {
    fn vertex_shader() -> ShaderRef {
        SKY.into()
    }
    fn fragment_shader() -> ShaderRef {
        SKY.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn depth_bias(&self) -> f32 {
        if self.params.flags.x > 0.5 {
            1000000.
        } else {
            -1000000.
        }
    }
}

#[derive(Component)]
struct SkyPass(bool);

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct CloudLayer {
    #[uniform(0)]
    field: CloudField,
    #[uniform(0)]
    eye: Vec4,
    #[uniform(0)]
    sun: Vec4,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    noise: Handle<Image>,
}

impl Material for CloudLayer {
    fn vertex_shader() -> ShaderRef {
        CLOUDS.into()
    }
    fn fragment_shader() -> ShaderRef {
        CLOUDS.into()
    }
}

#[derive(Component)]
struct CloudCamera {
    material: Handle<CloudLayer>,
    shadow: bool,
}

#[derive(Resource)]
struct SkyTargets {
    orbit: Handle<Image>,
    clouds: Handle<Image>,
    cloud_opacity: f32,
    cloud_resized: bool,
}

fn setup_sky(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<SkyLayer>>,
    mut cloud_mats: ResMut<Assets<CloudLayer>>,
    cloud_images: Res<CloudImages>,
    mut images: ResMut<Assets<Image>>,
) {
    let mut image = Image::new_fill(
        Extent3d::default(),
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::bevy_default(),
        RenderAssetUsages::default(),
    );
    image.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
    let orbit = images.add(image);
    let clouds = cloud_images.view.clone();
    let mut triangle = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    triangle.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-1., -1., 0.], [3., -1., 0.], [-1., 3., 0.]],
    );
    let mesh = meshes.add(triangle);
    for (layer, image, order) in [
        (CLOUD_LAYER, &clouds, -2),
        (SHADOW_LAYER, &cloud_images.shadow, -3),
    ] {
        let material = cloud_mats.add(CloudLayer {
            field: default(),
            eye: Vec4::ZERO,
            sun: Vec4::ZERO,
            noise: cloud_images.noise.clone(),
        });
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            RenderLayers::layer(layer),
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
        ));
        commands.spawn((
            Camera3d::default(),
            Camera {
                order,
                target: RenderTarget::Image(image.clone()),
                clear_color: ClearColorConfig::Custom(Color::NONE),
                is_active: false,
                ..default()
            },
            Tonemapping::None,
            Msaa::Off,
            RenderLayers::layer(layer),
            CloudCamera {
                material,
                shadow: layer == SHADOW_LAYER,
            },
        ));
    }
    commands.insert_resource(SkyTargets {
        orbit: orbit.clone(),
        clouds: clouds.clone(),
        cloud_opacity: 0.,
        cloud_resized: false,
    });
    for foreground in [false, true] {
        let mut params = SkyUniforms::default();
        params.flags.x = foreground as u8 as f32;
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mats.add(SkyLayer {
                params,
                orbit: orbit.clone(),
                clouds: clouds.clone(),
            })),
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
            SkyPass(foreground),
        ));
    }
}

fn render_size(window: &Window, settings: &GameSettings) -> UVec2 {
    ((window.resolution.physical_size() * settings.render_scale + 50) / 100).max(UVec2::ONE)
}

fn resize(images: &mut Assets<Image>, handle: &Handle<Image>, size: UVec2) -> bool {
    if !images.get(handle).is_some_and(|im| im.size() != size) {
        return false;
    }
    images.get_mut(handle).unwrap().resize(Extent3d {
        width: size.x,
        height: size.y,
        depth_or_array_layers: 1,
    });
    true
}

fn update_cloud_view(
    session: Res<GameSession>,
    settings: Res<GameSettings>,
    window: Option<Single<&Window, With<PrimaryWindow>>>,
    main: Single<(&MainCamera, &Transform), Without<CloudCamera>>,
    mut cameras: Query<(&CloudCamera, &mut Camera, &mut Transform, &mut Projection)>,
    (mut target, orbit): (ResMut<SkyTargets>, Res<clouds::OrbitalClouds>),
    (mut images, mut mats): (ResMut<Assets<Image>>, ResMut<Assets<CloudLayer>>),
) {
    // Bevy can remove the primary window before the last Update finishes.
    let Some(window) = window else { return };
    let (view, transform) = *main;
    let p = &session.player;
    let surface = session.scene == SceneMode::Surface;
    let visible = if surface {
        session.weather.regime.enabled && view.underground < 1. && !p.eye_in_water && !p.eye_in_lava
    } else {
        orbit.view.is_some()
    };
    target.cloud_opacity = if surface && visible && p.eye_y() < FULL_ORBIT {
        1. - view.underground
    } else {
        0.
    };
    target.cloud_resized = false;
    let shadow = clouds::CloudProjection::new(&session, &settings);
    let (field, eye, sun) = orbit.view.unwrap_or_else(|| {
        let field = CloudField::surface(&session, &settings);
        let center = Vec3::new(p.x, session.weather.regime.deck().x - field.shell.x, p.z);
        let high = smooth_band(p.y as f64, ORBITAL_BLEND_START_Y, FULL_ORBIT) as f32;
        (
            field,
            (transform.translation - center).extend(high),
            vec3(session.sun_dir).extend(1. - session.eclipse_coverage as f32),
        )
    });
    for (pass, mut cam, mut tf, mut projection) in &mut cameras {
        cam.is_active = if pass.shadow {
            surface && shadow.anchor.w > 0. && view.underground < 1.
        } else {
            visible
        };
        if !cam.is_active {
            continue;
        }
        let mat = mats.get_mut(&pass.material).unwrap();
        mat.field = field;
        mat.sun = sun;
        if pass.shadow {
            mat.eye = Vec4::new(0., field.shell.x, 0., -shadow.anchor.w);
        } else {
            let percent = clouds::quality(settings.quality).resolution_percent;
            let size = ((render_size(&window, &settings) * percent + 50) / 100).max(UVec2::ONE);
            target.cloud_resized = resize(&mut images, &target.clouds, size);
            tf.rotation = transform.rotation;
            if let Projection::Perspective(perspective) = &mut *projection {
                perspective.fov = settings.fov_deg.to_radians();
            }
            mat.eye = eye;
        }
    }
}

fn vec3(v: Vec3d) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

fn rgb(color: Color) -> Vec3 {
    let c = color.to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

pub fn sky_color(session: &GameSession, settings: &GameSettings) -> Color {
    let air = session.current_body.config.atmosphere;
    if !air.has_atmosphere {
        return Color::srgb(0.008, 0.016, 0.036);
    }
    let [r, g, b] = air.sky_color;
    let sf = session.sun_factor * settings.brightness / 255.;
    let weather = session.weather;
    let below = weather.below(session.player.y);
    let cast = weather.overcast * below;
    let flash = weather.flash * below;
    let rgb = Vec3::new(r as f32, g as f32, b as f32).lerp(Vec3::new(119., 135., 156.), cast) * sf
        + Vec3::new(0.26, 0.29, 0.38) * flash;
    Color::srgb(rgb.x, rgb.y, rgb.z)
}

fn surface_sky(s: &GameSession, settings: &GameSettings, y: f64) -> SkyUniforms {
    let sys = &s.current_system;
    let body = &s.current_body;
    let t = s.simulation_seconds;
    let frame = surface_frame(
        s.player.x as f64,
        s.player.z as f64,
        body.size_blocks as f64,
        Some(body_orientation(sys, body, t)),
    );
    let r = orbit_radius_at_height(body, y);
    let eye = space_planet_position(sys, body, t) + frame.normal.scale(r);
    let distance = (space_system_position(sys) - eye).length();
    let angular = (space_system_radius(sys) / distance).clamp(0.004, 1.0);
    let [red, green, blue] = sys.star.color;
    let mut params = SkyUniforms {
        sky: rgb(sky_color(s, settings)).extend(0.),
        sun: vec3(s.sun_dir).extend(angular as f32),
        star: rgb(Color::srgb_u8(red, green, blue)).extend(s.sun_factor),
        east: vec3(frame.east).extend(0.),
        up: vec3(frame.normal).extend(0.),
        south: vec3(frame.south).extend(0.),
        flags: Vec4::new(
            0.,
            body.config.atmosphere.strength() as f32,
            1. - s.eclipse_coverage as f32,
            -(1. - (space_planet_radius(body) / r).powi(2))
                .max(0.)
                .sqrt() as f32,
        ),
        ..default()
    };
    let mut bodies = sys
        .bodies()
        .into_iter()
        .filter(|other| other.id != body.id)
        .filter_map(|other| {
            let offset = space_planet_position(sys, other, t) - eye;
            let dist = offset.length();
            let size = space_planet_radius(other) / dist;
            let dir = orbit_vector_to_surface(frame, offset.normalize());
            (size > 0.001 && dir.y + size > params.flags.w as f64)
                .then_some((dist, vec3(dir).extend(size as f32)))
        })
        .collect::<Vec<_>>();
    bodies.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    for (slot, (_, disc)) in params
        .bodies
        .iter_mut()
        .zip(bodies.into_iter().take(5).rev())
    {
        *slot = disc;
    }
    params
}

fn orbit_overlay(y: f64, has_atmosphere: bool, distant_chunks: i32) -> Vec4 {
    let blend = smooth_band(y, ORBITAL_BLEND_START_Y, FULL_ORBIT) as f32;
    if has_atmosphere || blend == 0. || blend == 1. {
        return Vec4::W * blend;
    }
    // In vacuum, fill gaps behind the terrain first. Keep the inner 88%
    // opaque until the final ascent, then widen the transition inwards to
    // avoid a hard shrinking circle when looking straight down.
    let background = smooth_band(y, ORBITAL_BLEND_START_Y, ORBITAL_BLEND_START_Y + 16.);
    let retreat = smooth_band(y, FULL_ORBIT - 48., FULL_ORBIT) as f32;
    let far = (distant_chunks * CHUNK) as f32;
    let outer = far * (1. - retreat);
    let width = far * (0.12 + 0.64 * retreat);
    Vec4::new(outer - width, outer, background as f32, blend)
}

fn update_sky(
    session: Res<GameSession>,
    settings: Res<GameSettings>,
    window: Query<&Window, With<PrimaryWindow>>,
    (main, mut cameras): (Single<&MainCamera>, Query<&mut Camera, With<SpaceCamera>>),
    (target, mut images): (Res<SkyTargets>, ResMut<Assets<Image>>),
    mut mats: ResMut<Assets<SkyLayer>>,
    mut layers: Query<(&SkyPass, &MeshMaterial3d<SkyLayer>, &mut Visibility)>,
) {
    let space = session.scene == SceneMode::Space;
    let mut resized = false;
    let y = session.player.eye_y();
    if let Ok(mut camera) = cameras.get_single_mut() {
        if !matches!(camera.target, RenderTarget::Image(_)) {
            camera.target = RenderTarget::Image(target.orbit.clone());
        }
        if (space || y >= ORBITAL_BLEND_START_Y - 20.) && !window.is_empty() {
            resized = resize(
                &mut images,
                &target.orbit,
                render_size(window.single(), &settings),
            );
        }
    }
    let overlay = if space {
        Vec4::W
    } else {
        orbit_overlay(
            y,
            session.current_body.config.atmosphere.has_atmosphere,
            settings.distant_distance,
        )
    };
    for (pass, handle, mut visibility) in &mut layers {
        let active = if pass.0 {
            overlay.w > 0. || target.cloud_opacity > 0.
        } else {
            overlay.w < 1.
                && main.underground < 1.
                && !session.player.eye_in_water
                && !session.player.eye_in_lava
        };
        *visibility = if active {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if !active {
            continue;
        }
        if pass.0 {
            let deck = session.weather.regime.deck();
            let flags = Vec4::new(1., target.cloud_opacity, deck.x, deck.y);
            if resized
                || target.cloud_resized
                || mats
                    .get(handle)
                    .is_some_and(|m| m.params.sky != overlay || m.params.flags != flags)
            {
                let params = &mut mats.get_mut(handle).unwrap().params;
                params.sky = overlay;
                params.flags = flags;
            }
        } else if let Some(mat) = mats.get_mut(handle) {
            mat.params = surface_sky(&session, &settings, y);
            mat.params.sky.w = main.underground;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::planet_frame::{SURFACE_DATUM, SURFACE_EYE};

    #[test]
    fn vacuum_overlay_respects_view_distance_and_orbital_handoff() {
        for chunks in [12, 32, 64] {
            let far = (chunks * CHUNK) as f32;
            for altitude in [138., 169.] {
                let eye = altitude + SURFACE_DATUM + SURFACE_EYE;
                let vacuum = orbit_overlay(eye, false, chunks);
                assert!(vacuum.x > 0.8 * far && vacuum.x < vacuum.y);
                assert_eq!(vacuum.y, far);
                assert_eq!(vacuum.z, 1.);
                let air = orbit_overlay(eye, true, chunks);
                assert_eq!(air, Vec4::W * vacuum.w);
            }
            assert_eq!(
                orbit_overlay(ORBITAL_BLEND_START_Y, false, chunks),
                Vec4::ZERO
            );
            let last = orbit_overlay(FULL_ORBIT - 0.5, false, chunks);
            assert!(last.x < 0. && last.y < 1.);
            assert_eq!(orbit_overlay(FULL_ORBIT, false, chunks), Vec4::W);
        }
    }
}
