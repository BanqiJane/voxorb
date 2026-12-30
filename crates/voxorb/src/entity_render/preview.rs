//! Isolated studio. Only active while dressing, with the same rig as the surface.
use super::{spawn_player_rig, traveler::Motion, EntityRenderAssets, PlayerRig};
use crate::{
    state::{ActiveModal, UiState},
    ui::TryPose,
};
use bevy::{
    image::ImageSampler,
    prelude::*,
    render::{
        camera::{RenderTarget, ScalingMode},
        render_asset::RenderAssetUsages,
        render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages},
        view::RenderLayers,
    },
};
use bevy_egui::EguiUserTextures;

const LAYER: usize = 7;
pub(crate) struct PreviewPlugin;

impl Plugin for PreviewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, update.in_set(crate::SceneSync));
    }
}

#[derive(Component)]
struct Studio;

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut textures: ResMut<EguiUserTextures>,
    mut ui: ResMut<UiState>,
) {
    let mut target = Image::new_fill(
        Extent3d {
            width: 640,
            height: 800,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::bevy_default(),
        RenderAssetUsages::default(),
    );
    target.sampler = ImageSampler::linear();
    target.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
    let handle = images.add(target);
    ui.dressing.texture = Some(textures.add_image(handle.clone()));
    commands.spawn((
        Studio,
        Camera3d::default(),
        Camera {
            order: -5,
            is_active: false,
            target: RenderTarget::Image(handle),
            clear_color: ClearColorConfig::Custom(Color::NONE),
            ..default()
        },
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 2.20,
            },
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_xyz(0., 1.57, -5.).looking_at(Vec3::Y * 0.95, Vec3::Y),
        RenderLayers::layer(LAYER),
    ));
    for (pos, lux, color) in [
        (Vec3::new(3., 5., -4.), 10500., Color::srgb(1., 0.95, 0.87)),
        (Vec3::new(-4., 2., -2.), 5500., Color::srgb(0.72, 0.89, 1.)),
        (Vec3::new(-2., 4., 3.), 9200., Color::srgb(0.67, 0.96, 1.)),
    ] {
        commands.spawn((
            DirectionalLight {
                illuminance: lux,
                color,
                ..default()
            },
            Transform::from_translation(pos).looking_at(Vec3::ZERO, Vec3::Y),
            RenderLayers::layer(LAYER),
        ));
    }
}

fn update(
    mut commands: Commands,
    ui: Res<UiState>,
    time: Res<Time>,
    (assets, mut meshes): (Res<EntityRenderAssets>, ResMut<Assets<Mesh>>),
    mut camera: Query<&mut Camera, With<Studio>>,
    mut active: Local<Option<PlayerRig>>,
    mut transforms: Query<&mut Transform>,
) {
    let Ok(mut camera) = camera.get_single_mut() else {
        return;
    };
    camera.is_active = ui.modal == ActiveModal::Wardrobe;
    let room = &ui.dressing;
    let look = room.draft.worn;
    if let Some(model) = active.take_if(|r| !camera.is_active || r.look != look) {
        commands.entity(model.root).despawn_recursive();
    }
    if !camera.is_active {
        return;
    }
    let angle = Quat::from_rotation_y(room.yaw);
    let pose = if room.close_up {
        Transform::from_xyz(0., 0.95 - 1.51 * 2.05, 0.).with_scale(Vec3::splat(2.05))
    } else {
        Transform::IDENTITY
    }
    .with_rotation(angle);
    let rig = active.get_or_insert_with(|| {
        let rig = spawn_player_rig(
            &mut commands,
            &mut meshes,
            &assets.cloth,
            look,
            RenderLayers::layer(LAYER),
            false,
        );
        commands
            .entity(rig.root)
            .insert((pose, Visibility::Inherited));
        rig
    });
    if let Ok(mut root) = transforms.get_mut(rig.root) {
        *root = pose;
    }
    let t = time.elapsed_secs();
    let mut motion = Motion {
        time: t,
        ..default()
    };
    match room.pose {
        TryPose::Idle => {}
        TryPose::Run => motion.velocity = Vec3::NEG_Z * voxorb_core::player::SPRINT_SPEED,
        TryPose::Fly => motion.flying = true,
        TryPose::Strike => motion.swing = (1. - (t % 1.25) * 1.9).max(0.),
    }
    rig.animate(&mut transforms, motion, time.delta_secs().min(0.1));
}
