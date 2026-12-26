#![allow(dead_code)] // Bevy 0.15 ShaderType generates unused layout check functions.
//! Surface sky and compositing of the orbital camera. The orbital render target
//! has its own depth buffer; water, leaves, clouds and opaque terrain fade as
//! one resolved layer instead of blending individual triangles.
use crate::{
    space_render::{SpaceCamera, ORBITAL_BLEND_START_Y},
    state::{GameSession, GameSettings, SceneMode},
    voxel_render::{sync_camera_and_lighting, MainCamera},
};
use bevy::{
    asset::load_internal_asset,
    pbr::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
    render::{
        camera::RenderTarget,
        render_asset::RenderAssetUsages,
        render_resource::{
            AsBindGroup, Extent3d, PrimitiveTopology, ShaderRef, ShaderType, TextureDimension,
            TextureFormat, TextureUsages,
        },
        view::NoFrustumCulling,
    },
    window::PrimaryWindow,
};
use voxorb_core::{
    eclipse::Vec3d,
    orbits::body_orientation,
    planet_frame::{
        orbit_radius_at_height, orbit_vector_to_surface, smooth_band, space_planet_radius,
        surface_frame, HANDOFF_ALTITUDE, SURFACE_EYE,
    },
    space_navigation::{space_planet_position, space_system_position, space_system_radius},
};

const SKY: Handle<Shader> = Handle::weak_from_u128(0x60d0_16a2_97a1_46a2_b811_bf37_9312_3241);
pub const FULL_ORBIT: f64 = HANDOFF_ALTITUDE - 16.0;

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, SKY, "shaders/sky.wgsl", Shader::from_wgsl);
        app.add_plugins(MaterialPlugin::<SkyLayer>::default())
            .add_systems(Startup, setup_sky)
            .add_systems(
                Update,
                update_sky
                    .after(sync_camera_and_lighting)
                    .in_set(crate::SceneSync),
            );
    }
}

#[derive(Clone, Copy, Default, ShaderType)]
struct SkyUniforms {
    // Linear RGB. The background uses w for cave fade, the overlay for ascent.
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

#[derive(Resource)]
struct OrbitImage(Handle<Image>);

fn setup_sky(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<SkyLayer>>,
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
    commands.insert_resource(OrbitImage(orbit.clone()));
    let mut triangle = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    triangle.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-1., -1., 0.], [3., -1., 0.], [-1., 3., 0.]],
    );
    let mesh = meshes.add(triangle);
    for foreground in [false, true] {
        let mut params = SkyUniforms::default();
        params.flags.x = foreground as u8 as f32;
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mats.add(SkyLayer {
                params,
                orbit: orbit.clone(),
            })),
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
            SkyPass(foreground),
        ));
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
    Color::srgb(r as f32 * sf, g as f32 * sf, b as f32 * sf)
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

fn update_sky(
    session: Res<GameSession>,
    settings: Res<GameSettings>,
    window: Query<&Window, With<PrimaryWindow>>,
    (main, mut cameras): (Single<&MainCamera>, Query<&mut Camera, With<SpaceCamera>>),
    (target, mut images): (Res<OrbitImage>, ResMut<Assets<Image>>),
    mut mats: ResMut<Assets<SkyLayer>>,
    mut layers: Query<(&SkyPass, &MeshMaterial3d<SkyLayer>, &mut Visibility)>,
) {
    let space = session.scene == SceneMode::Space;
    let mut resized = false;
    let y = session.player.y as f64 + SURFACE_EYE;
    if let Ok(mut camera) = cameras.get_single_mut() {
        if !matches!(camera.target, RenderTarget::Image(_)) {
            camera.target = RenderTarget::Image(target.0.clone());
        }
        if (space || y >= ORBITAL_BLEND_START_Y - 20.) && !window.is_empty() {
            let size = ((window.single().resolution.physical_size() * settings.render_scale + 50)
                / 100)
                .max(UVec2::ONE);
            if images.get(&target.0).is_some_and(|im| im.size() != size) {
                resized = true;
                images.get_mut(&target.0).unwrap().resize(Extent3d {
                    width: size.x,
                    height: size.y,
                    depth_or_array_layers: 1,
                });
            }
        }
    }
    let blend = if space {
        1.
    } else {
        smooth_band(y, ORBITAL_BLEND_START_Y, FULL_ORBIT) as f32
    };
    for (pass, handle, mut visibility) in &mut layers {
        let active = if pass.0 {
            blend > 0.
        } else {
            blend < 1.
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
            if resized || mats.get(handle).is_some_and(|m| m.params.sky.w != blend) {
                mats.get_mut(handle).unwrap().params.sky.w = blend;
            }
        } else if let Some(mat) = mats.get_mut(handle) {
            mat.params = surface_sky(&session, &settings, y);
            mat.params.sky.w = main.underground;
        }
    }
}
