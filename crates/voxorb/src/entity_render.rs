//! Real 3D Bevy mesh rendering for mobs,
//! oak boats, item drops, and the player model.

use crate::hand::{full_block, ItemMeshes, BLOCK_SIZE, PIXEL_SIZE};
use crate::rowing::{arm_rotations, Rowing, SEAT, SIDES, UPPER_ARM};
use crate::state::{GameSession, SceneMode, UiState};
use crate::tools::ToolModels;
use crate::voxel_render::VoxelMaterials;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssetUsages;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::{HashMap, HashSet};
use voxorb_core::boats::{Boat, Passenger, PASSENGER_Z};
use voxorb_core::mobs::{mob_spec, MobKind};
use voxorb_core::perspective::Perspective;
use voxorb_core::player::GameMode;

pub struct EntityRenderPlugin;

mod aquatic;
mod boat_mesh;
mod breeding;
mod farm;
mod outfit;
mod preview;
mod sculpt;
mod traveler;
use bevy::render::view::RenderLayers;
pub(crate) use outfit::view_arm;
pub(crate) use preview::PreviewPlugin;
pub(crate) use traveler::swim_stroke_rate;
use traveler::{spawn_player_rig, PlayerRig};

impl Plugin for EntityRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_entity_render_assets)
            .add_systems(
                Update,
                (
                    sync_mob_models.in_set(crate::SceneSync),
                    breeding::sync_hearts.after(crate::SceneSync),
                    sync_boat_models.in_set(crate::SceneSync),
                    sync_drop_models,
                    sync_player_model.in_set(crate::SceneSync),
                ),
            );
    }
}

#[derive(Resource)]
struct EntityRenderAssets {
    heart: Handle<Mesh>,
    heart_material: Handle<StandardMaterial>,
    hull: Handle<Mesh>,
    oars: [Handle<Mesh>; 2],
    boat_material: Handle<StandardMaterial>,
    farm: HashMap<(MobKind, bool), farm::Model>,
    aquatic: HashMap<MobKind, aquatic::Model>,
    cloth: Handle<StandardMaterial>,
    cube: Handle<Mesh>,
    quad: Handle<Mesh>,
    hurt_mat: Handle<StandardMaterial>,
    face_mats: HashMap<FaceKey, Handle<StandardMaterial>>,
    color_mats: HashMap<[u8; 3], Handle<StandardMaterial>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum FaceKey {
    Duck,
    Goose,
    Chick,
    Zombie,
}

impl EntityRenderAssets {
    fn color_mat(
        &mut self,
        materials: &mut Assets<StandardMaterial>,
        rgb: [u8; 3],
    ) -> Handle<StandardMaterial> {
        if let Some(h) = self.color_mats.get(&rgb) {
            return h.clone();
        }
        let h = materials.add(StandardMaterial {
            base_color: Color::srgb_u8(rgb[0], rgb[1], rgb[2]),
            perceptual_roughness: 0.92,
            reflectance: 0.06,
            ..default()
        });
        self.color_mats.insert(rgb, h.clone());
        h
    }
}

fn hex_rgb(hex: u32) -> [u8; 3] {
    [
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    ]
}

fn build_face_image(key: FaceKey) -> Image {
    let mut px = vec![0u8; 16 * 16 * 4];
    let mut fill = |x0: usize, y0: usize, w: usize, h: usize, rgb: [u8; 3]| {
        for y in y0..(y0 + h).min(16) {
            for x in x0..(x0 + w).min(16) {
                let i = (y * 16 + x) * 4;
                px[i] = rgb[0];
                px[i + 1] = rgb[1];
                px[i + 2] = rgb[2];
                px[i + 3] = 255;
            }
        }
    };

    match key {
        FaceKey::Chick => {
            fill(0, 0, 16, 16, hex_rgb(0xffe598));
            for x in [2, 12] {
                fill(x, 5, 2, 3, hex_rgb(0x362722));
                fill(x, 5, 1, 1, [255, 255, 255]);
            }
        }
        FaceKey::Duck => {
            fill(0, 0, 16, 16, hex_rgb(0x246b47));
            fill(2, 5, 1, 1, hex_rgb(0xe8f4ec));
            fill(3, 5, 1, 2, hex_rgb(0x121814));
            fill(13, 5, 1, 1, hex_rgb(0xe8f4ec));
            fill(12, 5, 1, 2, hex_rgb(0x121814));
        }
        FaceKey::Goose => {
            fill(0, 0, 16, 16, hex_rgb(0xfbfaf6));
            fill(2, 5, 1, 1, [255, 255, 255]);
            fill(3, 5, 1, 2, hex_rgb(0x1a1a24));
            fill(13, 5, 1, 1, [255, 255, 255]);
            fill(12, 5, 1, 2, hex_rgb(0x1a1a24));
        }
        FaceKey::Zombie => {
            fill(0, 0, 16, 16, hex_rgb(0x4a8a4a));
            fill(3, 5, 3, 2, hex_rgb(0x132a13));
            fill(10, 5, 3, 2, hex_rgb(0x132a13));
            fill(5, 10, 6, 2, hex_rgb(0x132a13));
        }
    }

    let mut image = Image::new(
        Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::nearest();
    image
}

fn setup_entity_render_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Share the colored mesh pipeline with tools so the first equip in
    // third person doesn't have to wait for another shader variant.
    let mut cube = Mesh::from(Cuboid::new(1.0, 1.0, 1.0));
    cube.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        vec![[1.0_f32; 4]; cube.count_vertices()],
    );
    let cube = meshes.add(cube);
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let hurt_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.22, 0.22),
        perceptual_roughness: 0.9,
        ..default()
    });

    let mut face_mats = HashMap::new();
    for key in [
        FaceKey::Duck,
        FaceKey::Goose,
        FaceKey::Chick,
        FaceKey::Zombie,
    ] {
        let img = images.add(build_face_image(key));
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(img),
            perceptual_roughness: 0.92,
            reflectance: 0.05,
            ..default()
        });
        face_mats.insert(key, mat);
    }

    commands.insert_resource(EntityRenderAssets {
        heart: meshes.add(breeding::heart()),
        heart_material: materials.add(StandardMaterial {
            unlit: true,
            ..default()
        }),
        farm: farm::models(&mut meshes),
        aquatic: aquatic::models(&mut meshes),
        cloth: materials.add(StandardMaterial {
            perceptual_roughness: 0.92,
            reflectance: 0.09,
            ..default()
        }),
        hull: meshes.add(boat_mesh::hull()),
        oars: SIDES.map(|side| meshes.add(boat_mesh::oar(side))),
        boat_material: materials.add(StandardMaterial {
            perceptual_roughness: 0.77,
            reflectance: 0.15,
            ..default()
        }),
        cube,
        quad,
        hurt_mat,
        face_mats,
        color_mats: HashMap::new(),
    });
    commands.insert_resource(MobModelStore::default());
    commands.insert_resource(BoatModelStore::default());
    commands.insert_resource(DropModelStore::default());
    commands.insert_resource(PlayerModelStore::default());
}

// ============================================================
// Mobs
// ============================================================

struct MobRig {
    farm: Option<farm::Joints>,
    root: Entity,
    legs: Vec<Entity>,
    wings: Vec<(Entity, f32)>,
    parts: Vec<(Entity, Handle<StandardMaterial>)>,
    flashing: bool,
    flap_phase: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct MobLook {
    kind: MobKind,
    juvenile: bool,
    shorn: bool,
}

impl MobLook {
    fn passenger(who: Passenger) -> Option<Self> {
        match who {
            Passenger::Companion => None,
            Passenger::Animal {
                kind,
                juvenile_age,
                wool_ready_at,
                ..
            } => Some(Self {
                kind,
                juvenile: juvenile_age.is_some(),
                shorn: wool_ready_at.is_some(),
            }),
        }
    }
}

#[derive(Resource, Default)]
struct MobModelStore {
    rigs: HashMap<u64, (MobLook, MobRig)>,
}

fn spawn_box_child(
    commands: &mut Commands,
    parent: Entity,
    cube: &Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    (size, pos): ([f32; 3], [f32; 3]),
    rot: Quat,
    parts: &mut Vec<(Entity, Handle<StandardMaterial>)>,
) -> Entity {
    let e = commands
        .spawn((
            Mesh3d(cube.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(Vec3::from_array(pos))
                .with_rotation(rot)
                .with_scale(Vec3::from_array(size)),
        ))
        .id();
    commands.entity(parent).add_child(e);
    parts.push((e, mat));
    e
}

fn spawn_head_with_face(
    commands: &mut Commands,
    parent: Entity,
    assets: &EntityRenderAssets,
    head_mat: Handle<StandardMaterial>,
    face_key: FaceKey,
    (size, pos): ([f32; 3], [f32; 3]),
    parts: &mut Vec<(Entity, Handle<StandardMaterial>)>,
) {
    spawn_box_child(
        commands,
        parent,
        &assets.cube,
        head_mat,
        (size, pos),
        Quat::IDENTITY,
        parts,
    );
    if let Some(fmat) = assets.face_mats.get(&face_key) {
        let z_off = size[2] * 0.5 + 0.004;
        let fe = commands
            .spawn((
                Mesh3d(assets.quad.clone()),
                MeshMaterial3d(fmat.clone()),
                Transform::from_translation(Vec3::new(pos[0], pos[1], pos[2] + z_off))
                    .with_scale(Vec3::new(size[0], size[1], 1.0)),
            ))
            .id();
        commands.entity(parent).add_child(fe);
        parts.push((fe, fmat.clone()));
    }
}

fn spawn_mob_rig(
    commands: &mut Commands,
    assets: &mut EntityRenderAssets,
    materials: &mut Assets<StandardMaterial>,
    look: MobLook,
    pos: Vec3,
    yaw: f32,
) -> MobRig {
    let MobLook {
        kind,
        juvenile,
        shorn,
    } = look;
    let root = commands
        .spawn((
            Transform::from_translation(pos)
                .with_scale(Vec3::splat(kind.model_scale(juvenile)))
                .with_rotation(Quat::from_rotation_y(yaw + std::f32::consts::PI)),
            Visibility::default(),
        ))
        .id();

    let mut legs = Vec::new();
    let mut wings = Vec::new();
    let mut parts = Vec::new();
    let cube = assets.cube.clone();

    match kind {
        MobKind::Fish(_)
        | MobKind::Tadpole
        | MobKind::Frog
        | MobKind::Squid
        | MobKind::SeaTurtle
        | MobKind::Dolphin
        | MobKind::Whale => {
            return assets.aquatic[&kind].spawn(commands, root, &assets.cloth);
        }
        MobKind::Zombie => {
            let body_m = assets.color_mat(materials, hex_rgb(0x3a7a3a));
            let head_m = assets.color_mat(materials, hex_rgb(0x4a8a4a));
            let limb_m = assets.color_mat(materials, hex_rgb(0x34345e));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.5, 0.68, 0.28], [0.0, 1.05, 0.0]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                FaceKey::Zombie,
                ([0.46, 0.46, 0.46], [0.0, 1.62, 0.0]),
                &mut parts,
            );
            // Outstretched zombie arms
            for sx in [-1.0_f32, 1.0] {
                let arm_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.34, 1.32, 0.05)
                            .with_rotation(Quat::from_rotation_x(-1.4)),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(arm_pivot);
                spawn_box_child(
                    commands,
                    arm_pivot,
                    &cube,
                    limb_m.clone(),
                    ([0.18, 0.62, 0.18], [0.0, -0.26, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
            }
            // Legs
            for sx in [-1.0_f32, 1.0] {
                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.13, 0.72, 0.0),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    limb_m.clone(),
                    ([0.2, 0.72, 0.2], [0.0, -0.36, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Duck => {
            let body_m = assets.color_mat(
                materials,
                hex_rgb(if juvenile { 0xffda73 } else { 0x8a6445 }),
            );
            let head_m = assets.color_mat(
                materials,
                hex_rgb(if juvenile { 0xffe598 } else { 0x246b47 }),
            );
            let wing_m = assets.color_mat(
                materials,
                hex_rgb(if juvenile { 0xdba24d } else { 0x6f4e34 }),
            );
            let leg_m = assets.color_mat(materials, hex_rgb(0xe37f24));
            let beak_m = assets.color_mat(materials, hex_rgb(0xe8aa25));
            let ring_m = assets.color_mat(materials, hex_rgb(0xf4f2ec));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.38, 0.27, 0.50], [0.0, 0.32, -0.02]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                wing_m.clone(),
                ([0.20, 0.12, 0.14], [0.0, 0.40, -0.30]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                ring_m,
                ([0.24, 0.07, 0.22], [0.0, 0.46, 0.20]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                if juvenile {
                    FaceKey::Chick
                } else {
                    FaceKey::Duck
                },
                ([0.25, 0.24, 0.24], [0.0, 0.57, 0.21]),
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                beak_m,
                ([0.19, 0.06, 0.18], [0.0, 0.53, 0.40]),
                Quat::IDENTITY,
                &mut parts,
            );

            for sx in [-1.0_f32, 1.0] {
                let wing_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.19, 0.43, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(wing_pivot);
                spawn_box_child(
                    commands,
                    wing_pivot,
                    &cube,
                    wing_m.clone(),
                    ([0.06, 0.19, 0.36], [sx * 0.03, -0.095, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                wings.push((wing_pivot, sx));

                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.11, 0.20, -0.03),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.07, 0.20, 0.07], [0.0, -0.10, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.12, 0.03, 0.15], [0.0, -0.19, 0.03]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Goose => {
            let body_m = assets.color_mat(
                materials,
                hex_rgb(if juvenile { 0xffedb0 } else { 0xfbfaf6 }),
            );
            let head_m = assets.color_mat(
                materials,
                hex_rgb(if juvenile { 0xffe598 } else { 0xfbfaf6 }),
            );
            let wing_m = assets.color_mat(
                materials,
                hex_rgb(if juvenile { 0xcab881 } else { 0xebe9e1 }),
            );
            let leg_m = assets.color_mat(materials, hex_rgb(0xe8751a));
            let beak_m = assets.color_mat(materials, hex_rgb(0xf07f1c));
            let knob_m = assets.color_mat(materials, hex_rgb(0xd95614));

            spawn_box_child(
                commands,
                root,
                &cube,
                body_m.clone(),
                ([0.44, 0.34, 0.58], [0.0, 0.43, -0.02]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                wing_m.clone(),
                ([0.24, 0.15, 0.14], [0.0, 0.52, -0.35]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                body_m,
                ([0.16, 0.30, 0.16], [0.0, 0.68, 0.20]),
                Quat::IDENTITY,
                &mut parts,
            );
            spawn_head_with_face(
                commands,
                root,
                assets,
                head_m,
                if juvenile {
                    FaceKey::Chick
                } else {
                    FaceKey::Goose
                },
                ([0.24, 0.22, 0.24], [0.0, 0.87, 0.23]),
                &mut parts,
            );
            spawn_box_child(
                commands,
                root,
                &cube,
                beak_m,
                ([0.16, 0.08, 0.18], [0.0, 0.84, 0.42]),
                Quat::IDENTITY,
                &mut parts,
            );
            if !juvenile {
                spawn_box_child(
                    commands,
                    root,
                    &cube,
                    knob_m,
                    ([0.10, 0.09, 0.08], [0.0, 0.91, 0.36]),
                    Quat::IDENTITY,
                    &mut parts,
                );
            }

            for sx in [-1.0_f32, 1.0] {
                let wing_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.22, 0.57, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(wing_pivot);
                spawn_box_child(
                    commands,
                    wing_pivot,
                    &cube,
                    wing_m.clone(),
                    ([0.07, 0.24, 0.42], [sx * 0.035, -0.12, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                wings.push((wing_pivot, sx));

                let leg_pivot = commands
                    .spawn((
                        Transform::from_xyz(sx * 0.12, 0.28, -0.02),
                        Visibility::default(),
                    ))
                    .id();
                commands.entity(root).add_child(leg_pivot);
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.08, 0.28, 0.08], [0.0, -0.14, 0.0]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                spawn_box_child(
                    commands,
                    leg_pivot,
                    &cube,
                    leg_m.clone(),
                    ([0.14, 0.03, 0.17], [0.0, -0.27, 0.03]),
                    Quat::IDENTITY,
                    &mut parts,
                );
                legs.push(leg_pivot);
            }
        }
        MobKind::Chicken | MobKind::Pig | MobKind::Sheep | MobKind::Cow => {
            let model = assets
                .farm
                .get(&(kind, juvenile))
                .unwrap_or(&assets.farm[&(kind, false)]);
            return model.spawn(commands, root, &assets.cloth, shorn, juvenile);
        }
    }

    MobRig {
        farm: None,
        root,
        legs,
        wings,
        parts,
        flashing: false,
        flap_phase: 0.0,
    }
}

fn sync_mob_models(
    mut commands: Commands,
    (time, ui): (Res<Time>, Res<UiState>),
    session: Res<GameSession>,
    (mut assets, mut materials): (ResMut<EntityRenderAssets>, ResMut<Assets<StandardMaterial>>),
    mut store: ResMut<MobModelStore>,
    mut tf_q: Query<&mut Transform>,
    mut mat_q: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    if session.scene != SceneMode::Surface {
        for (_, (_, rig)) in store.rigs.drain() {
            commands.entity(rig.root).despawn_recursive();
        }
        return;
    }

    let dt = if ui.pauses_world() {
        0.
    } else {
        time.delta_secs().min(0.1)
    };
    let mut alive_ids = HashSet::with_capacity(session.mobs.mobs.len());

    for m in &session.mobs.mobs {
        if (m.x - session.player.x).hypot(m.z - session.player.z) > 80. {
            continue;
        }
        alive_ids.insert(m.id);
        let look = MobLook {
            kind: m.kind,
            juvenile: m.is_juvenile(),
            shorn: m.wool_ready_at.is_some(),
        };
        if store.rigs.get(&m.id).is_some_and(|(old, _)| *old != look) {
            let (_, old) = store.rigs.remove(&m.id).unwrap();
            commands.entity(old.root).despawn_recursive();
        }
        let (_, rig) = store.rigs.entry(m.id).or_insert_with(|| {
            (
                look,
                spawn_mob_rig(
                    &mut commands,
                    &mut assets,
                    &mut materials,
                    look,
                    Vec3::new(m.x, m.y, m.z),
                    m.yaw,
                ),
            )
        });

        // Root transform (m.yaw faces -Z in simulation; model faces +Z, so add PI)
        if let Ok(mut tf) = tf_q.get_mut(rig.root) {
            tf.translation = Vec3::new(m.x, m.y, m.z);
            tf.rotation = Quat::from_rotation_y(m.yaw + std::f32::consts::PI);
            if rig.farm.is_none() {
                let dip = if m.kind.is_aquatic() { 0.14 } else { 0.42 };
                tf.rotation *= Quat::from_rotation_x(dip * m.bite_pose());
            }
        }

        if m.kind.is_aquatic() {
            assets.aquatic[&m.kind].animate(m, rig, &mut tf_q);
        }
        // Leg walking animation
        let moving = m.vx.hypot(m.vz) > 0.2;
        let leg_count = rig.legs.len();
        for (i, &leg_e) in rig.legs.iter().enumerate() {
            if let Ok(mut tf) = tf_q.get_mut(leg_e) {
                let ph = if leg_count == 2 {
                    (i % 2) as f32 * std::f32::consts::PI
                } else if i == 0 || i == 3 {
                    0.0
                } else {
                    std::f32::consts::PI
                };
                let ang = if moving {
                    (m.walk_phase + ph).sin() * 0.55
                } else {
                    0.0
                };
                tf.rotation = Quat::from_rotation_x(ang);
            }
        }

        // Bird wing flapping animation
        if !rig.wings.is_empty() {
            let flap = if !m.on_ground || m.flee_timer > 0.0 {
                rig.flap_phase += dt * 18.0;
                0.35 + rig.flap_phase.sin().abs() * 0.75
            } else if moving {
                m.walk_phase.sin().abs() * 0.16
            } else {
                0.0
            };
            for &(wing_e, side) in &rig.wings {
                if let Ok(mut tf) = tf_q.get_mut(wing_e) {
                    tf.rotation = Quat::from_rotation_z(side * flap);
                }
            }
        }

        // Hurt red flash swap
        let want_flash = m.flash > 0.15;
        if want_flash != rig.flashing {
            rig.flashing = want_flash;
            for (pe, base_mat) in &rig.parts {
                if let Ok(mut mm) = mat_q.get_mut(*pe) {
                    mm.0 = if want_flash {
                        assets.hurt_mat.clone()
                    } else {
                        base_mat.clone()
                    };
                }
            }
        }
        if let Some(joints) = &mut rig.farm {
            joints.animate(m, session.simulation_seconds, dt, &mut tf_q);
        }
    }

    // Despawn removed mobs
    let dead: Vec<u64> = store
        .rigs
        .keys()
        .copied()
        .filter(|id| !alive_ids.contains(id))
        .collect();
    for id in dead {
        if let Some((_, rig)) = store.rigs.remove(&id) {
            commands.entity(rig.root).despawn_recursive();
        }
    }
}

// ============================================================
// Oak Boats
// ============================================================

#[derive(Resource, Default)]
struct BoatModelStore {
    rigs: Vec<BoatRig>,
}

struct BoatRig {
    root: Entity,
    oars: [Entity; 2],
    passenger: Option<PassengerRig>,
}

struct PassengerRig {
    who: Passenger,
    root: Entity,
    head: Option<Entity>,
}

fn boat_pose(boat: &Boat) -> Transform {
    Transform::from_xyz(boat.x, boat.y + 0.22, boat.z)
        .with_rotation(Quat::from_rotation_y(boat.yaw))
}

fn spawn_boat_mesh(
    commands: &mut Commands,
    assets: &EntityRenderAssets,
    pose: Transform,
    oar_poses: [Transform; 2],
) -> BoatRig {
    let material = MeshMaterial3d(assets.boat_material.clone());
    let root = commands
        .spawn((Mesh3d(assets.hull.clone()), material.clone(), pose))
        .id();
    let oars = std::array::from_fn(|i| {
        let oar = commands
            .spawn((
                Mesh3d(assets.oars[i].clone()),
                material.clone(),
                oar_poses[i],
            ))
            .id();
        commands.entity(root).add_child(oar);
        oar
    });
    BoatRig {
        root,
        oars,
        passenger: None,
    }
}

fn spawn_passenger(
    commands: &mut Commands,
    assets: &mut EntityRenderAssets,
    materials: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    passenger: Passenger,
) -> PassengerRig {
    let (root, head) = match passenger {
        Passenger::Companion => {
            let sailor = spawn_player_rig(
                commands,
                meshes,
                &assets.cloth,
                traveler::companion(),
                RenderLayers::default(),
                true,
            );
            (sailor.root, Some(sailor.head))
        }
        Passenger::Animal { kind, .. } => {
            let pos = Vec3::new(0., 0.097, PASSENGER_Z);
            // Face the stern to leave the rower's shoulders clear.
            let rig = spawn_mob_rig(
                commands,
                assets,
                materials,
                MobLook::passenger(passenger).unwrap(),
                pos,
                std::f32::consts::PI,
            );
            if !mob_spec(kind).bird {
                // A removable board widens the rear bench for four feet.
                let wood = assets.color_mat(materials, hex_rgb(0xad703e));
                spawn_box_child(
                    commands,
                    rig.root,
                    &assets.cube,
                    wood,
                    ([0.9, 0.065, 0.94], [0., -0.034, 0.]),
                    Quat::IDENTITY,
                    &mut Vec::new(),
                );
            }
            (rig.root, None)
        }
    };
    PassengerRig {
        who: passenger,
        root,
        head,
    }
}

fn sync_boat_models(
    mut commands: Commands,
    session: Res<GameSession>,
    (mut assets, mut materials): (ResMut<EntityRenderAssets>, ResMut<Assets<StandardMaterial>>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut store: ResMut<BoatModelStore>,
    mut tf_q: Query<&mut Transform>,
) {
    let boats = if session.scene == SceneMode::Surface {
        session.boats.as_slice()
    } else {
        &[]
    };
    if store.rigs.len() > boats.len() {
        for rig in store.rigs.drain(boats.len()..) {
            commands.entity(rig.root).despawn_recursive();
        }
    }

    let idle = Rowing::default().oars();
    for (i, boat) in boats.iter().enumerate() {
        let pose = boat_pose(boat);
        let oars = if session.player.mounted_boat == Some(i) {
            session.rowing.oars()
        } else {
            idle
        };
        if let Some(rig) = store.rigs.get(i) {
            if let Ok(mut tf) = tf_q.get_mut(rig.root) {
                tf.set_if_neq(pose);
            }
            for (e, oar) in rig.oars.into_iter().zip(oars) {
                if let Ok(mut tf) = tf_q.get_mut(e) {
                    tf.set_if_neq(oar);
                }
            }
        } else {
            store
                .rigs
                .push(spawn_boat_mesh(&mut commands, &assets, pose, oars));
        }
        let rig = &mut store.rigs[i];
        // Age changes every frame, but only maturity requires a new rig.
        if rig.passenger.as_ref().map(|p| MobLook::passenger(p.who))
            != boat.passenger.map(MobLook::passenger)
        {
            if let Some(old) = rig.passenger.take() {
                commands.entity(old.root).despawn_recursive();
            }
            if let Some(who) = boat.passenger {
                let passenger =
                    spawn_passenger(&mut commands, &mut assets, &mut materials, &mut meshes, who);
                commands.entity(rig.root).add_child(passenger.root);
                rig.passenger = Some(passenger);
            }
        }
        if let Some(head) = rig.passenger.as_ref().and_then(|p| p.head) {
            if let Ok(mut tf) = tf_q.get_mut(head) {
                let t = session.simulation_seconds;
                tf.rotation = Quat::from_rotation_y(0.62 * (t * 0.76).sin() as f32)
                    * Quat::from_rotation_x(-0.08 + 0.06 * (t * 1.52).sin() as f32);
            }
        }
    }
}

// ============================================================
// Item Drops
// ============================================================

#[derive(Resource, Default)]
struct DropModelStore {
    entries: Vec<(Entity, u16)>,
}

#[allow(clippy::too_many_arguments)]
fn sync_drop_models(
    mut commands: Commands,
    session: Res<GameSession>,
    mut items: ResMut<ItemMeshes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mats: Res<VoxelMaterials>,
    mut store: ResMut<DropModelStore>,
    tools: Res<ToolModels>,
    mut models: Query<(
        &mut Transform,
        &mut Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    if session.scene != SceneMode::Surface {
        for (e, _) in store.entries.drain(..) {
            commands.entity(e).despawn_recursive();
        }
        return;
    }

    let mut appearance = |id| {
        if let Some(mesh) = tools.meshes.get(&id) {
            return (mesh.clone(), tools.material.clone());
        }
        let mesh = items.get(id, &mut meshes).unwrap_or_default();
        let material = if full_block(id) {
            mats.block_item(id, false)
        } else {
            &tools.material
        };
        (mesh, material.clone())
    };
    let want = session.drops.drops.len();
    while store.entries.len() < want {
        let idx = store.entries.len();
        let id = session.drops.drops[idx].id;
        let (mesh, mat) = appearance(id);
        let e = commands
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(mat),
                drop_pose(&session.drops.drops[idx], tools.meshes.contains_key(&id)),
            ))
            .id();
        store.entries.push((e, id));
    }
    while store.entries.len() > want {
        if let Some((e, _)) = store.entries.pop() {
            commands.entity(e).despawn_recursive();
        }
    }

    for (d, (e, cached_id)) in session.drops.drops.iter().zip(store.entries.iter_mut()) {
        if let Ok((mut tf, mut mesh, mut mat)) = models.get_mut(*e) {
            if *cached_id != d.id {
                *cached_id = d.id;
                (mesh.0, mat.0) = appearance(d.id);
                commands
                    .entity(*e)
                    .remove::<bevy::render::primitives::Aabb>();
            }
            *tf = drop_pose(d, tools.meshes.contains_key(&d.id));
        }
    }
}

pub(crate) fn drop_center(d: &voxorb_core::drops::ItemDrop) -> Vec3 {
    let bob = (d.spin * 1.5).sin() * 0.06;
    Vec3::new(d.x, d.y + 0.18 + bob, d.z)
}

fn drop_pose(d: &voxorb_core::drops::ItemDrop, tool: bool) -> Transform {
    let mut tf =
        Transform::from_translation(drop_center(d)).with_rotation(Quat::from_rotation_y(d.spin));
    if tool {
        tf.rotate_local_z(-0.58);
        tf.translation -= tf.rotation * Vec3::Y * 0.046;
        tf.scale = Vec3::splat(0.86);
    } else if full_block(d.id) {
        tf.scale = Vec3::splat(0.28 / BLOCK_SIZE);
    } else {
        // Hand sprites are offset to meet the grip. Center them on the spin axis.
        tf.scale = Vec3::splat(0.36 / (16.0 * PIXEL_SIZE));
        tf.translation.y -= 2.5 * PIXEL_SIZE * tf.scale.y;
    }
    tf
}

// ============================================================
// Player model (also visible in first person while rowing)
// ============================================================

#[derive(Resource, Default)]
struct PlayerModelStore {
    rig: Option<PlayerRig>,
}

fn sync_player_model(
    mut commands: Commands,
    (time, ui): (Res<Time>, Res<UiState>),
    session: Res<GameSession>,
    (assets, mut meshes, tools): (
        Res<EntityRenderAssets>,
        ResMut<Assets<Mesh>>,
        Res<ToolModels>,
    ),
    mut store: ResMut<PlayerModelStore>,
    mut tf_q: Query<&mut Transform>,
    mut vis_q: Query<&mut Visibility>,
) {
    let p = &session.player;
    let look = p.wardrobe.worn;
    if let Some(old) = store.rig.take_if(|r| r.look != look) {
        commands.entity(old.root).despawn_recursive();
    }
    let rig = store.rig.get_or_insert_with(|| {
        spawn_player_rig(
            &mut commands,
            &mut meshes,
            &assets.cloth,
            look,
            RenderLayers::default(),
            false,
        )
    });
    let boat = p.mounted_boat.and_then(|i| session.boats.get(i));
    let first = session.perspective == Perspective::First;
    let visible = session.scene == SceneMode::Surface
        && p.y < 191.0
        && (!first || boat.is_some())
        && p.mode != GameMode::Spectator
        && !p.in_shuttle();

    if let Ok(mut vis) = vis_q.get_mut(rig.root) {
        *vis = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if !visible {
        return;
    }

    if let Ok(mut vis) = vis_q.get_mut(rig.head) {
        *vis = if first {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
    let selected = p.inventory.slots[p.selected_slot]
        .as_ref()
        .map(|s| s.id)
        .filter(|id| boat.is_none() && tools.meshes.contains_key(id));
    if rig.held.map(|(_, id)| id) != selected {
        if let Some((entity, _)) = rig.held.take() {
            commands.entity(entity).despawn_recursive();
        }
        if let Some(id) = selected {
            let mut pose = Transform::from_xyz(0., -outfit::PALM_DISTANCE, -0.035)
                .with_scale(Vec3::splat(1.55));
            if voxorb_core::blocks::item_def(id).is_some_and(|def| def.bucket) {
                pose.rotation = Quat::from_rotation_x(-0.58);
                pose.translation -= pose.rotation * (pose.scale * crate::tools::BUCKET_GRIP);
            } else {
                pose.rotation = Quat::from_rotation_z(-0.42)
                    * Quat::from_rotation_x(-1.24)
                    * Quat::from_rotation_y(-0.54);
            }
            let entity = commands
                .spawn((
                    Mesh3d(tools.meshes[&id].clone()),
                    MeshMaterial3d(tools.material.clone()),
                    pose,
                ))
                .id();
            commands.entity(rig.arms[1].elbow).add_child(entity);
            rig.held = Some((entity, id));
        }
    }
    if let Some(boat) = boat {
        // Keep the body on the bench while the camera and head can look around.
        if let Ok(mut tf) = tf_q.get_mut(rig.root) {
            *tf = boat_pose(boat) * Transform::from_translation(SEAT);
        }
        if let Ok(mut tf) = tf_q.get_mut(rig.head) {
            tf.rotation = Quat::from_rotation_y(1.25 * (p.yaw - boat.yaw).sin())
                * Quat::from_rotation_x(p.pitch.clamp(-1.15, 1.15));
        }
        rig.seated(&mut tf_q);
        for ((arm, side), oar) in rig.arms.iter().zip(SIDES).zip(session.rowing.oars()) {
            if let Ok([mut shoulder, mut elbow]) = tf_q.get_many_mut([arm.shoulder, arm.elbow]) {
                (shoulder.rotation, elbow.rotation) =
                    arm_rotations(side, shoulder.translation, oar);
            }
        }
        return;
    }

    let facing = Quat::from_rotation_y(p.yaw);
    if let Ok(mut root) = tf_q.get_mut(rig.root) {
        *root = Transform::from_xyz(p.x, p.y, p.z).with_rotation(facing);
    }
    let swimming = p.swim_mode();
    let pose = traveler::Motion {
        time: (session.simulation_seconds % 10000.) as f32,
        velocity: facing.inverse() * Vec3::new(p.vx, p.vy, p.vz),
        pitch: p.pitch,
        crouch: p.crouch_amount(),
        prone: p.prone_amount(),
        flying: p.flying,
        jumping: !p.on_ground && !p.flying && swimming.is_none() && p.vy.abs() > 0.01,
        swimming,
        swing: p.swing_timer,
        armed: selected.is_some(),
    };
    let dt = if ui.pauses_world() {
        0.
    } else {
        time.delta_secs().min(0.1)
    };
    rig.animate(&mut tf_q, pose, dt);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rowing::GRIP;
    use crate::{
        input_sim::InputSimPlugin,
        session_tests::Scratch,
        state::UiState,
        voxel_render::{sync_camera_and_lighting, MainCamera},
    };
    use bevy::{
        input::mouse::{MouseMotion, MouseWheel},
        render::view::RenderLayers,
        window::{WindowCloseRequested, WindowFocused},
    };
    use voxorb_core::{block_ids::item, blocks::ItemStack, boats::ROWER_EYE_Z};

    fn ocean_app(file: &Scratch) -> (App, Entity) {
        let (mut game, settings) = GameSession::bootstrap(&file.options()).unwrap();
        // Open ocean on the default seed. Cross a chunk boundary at uneven frame times.
        let (x, z) = (6536.5, -2679.5);
        for cz in [-168, -169] {
            game.world.ensure_chunk(408, cz);
        }
        let sea = game.world.terrain.config.sea_level as f32;
        let y = Boat::water_surface_at(&game.world, x, sea, z).unwrap();
        game.boats.push(Boat {
            x,
            y,
            z,
            yaw: 0.,
            speed: 0.,
            passenger: None,
        });
        game.player.yaw = 0.;
        game.player.mounted_boat = Some(0);
        game.player.inventory.slots[0] = Some(ItemStack::new(item::IRON_PICKAXE, 1, None));
        game.perspective = Perspective::ThirdBack;
        let mut app = App::new();
        app.add_plugins((EntityRenderPlugin, InputSimPlugin))
            .add_systems(Startup, crate::tools::setup)
            .add_systems(Update, sync_camera_and_lighting.in_set(crate::SceneSync))
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<VoxelMaterials>()
            .init_resource::<ItemMeshes>()
            .init_resource::<AmbientLight>()
            .init_resource::<ClearColor>()
            .init_resource::<Time>()
            .init_resource::<UiState>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_event::<MouseMotion>()
            .add_event::<MouseWheel>()
            .add_event::<WindowCloseRequested>()
            .add_event::<WindowFocused>()
            .insert_resource(game)
            .insert_resource(settings);
        let camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                MainCamera::default(),
                DistanceFog::default(),
                RenderLayers::default(),
            ))
            .id();
        app.update();
        (app, camera)
    }

    #[test]
    fn wardrobe_pauses_boat_and_discards_unconfirmed_changes() {
        use crate::state::ActiveModal;
        use voxorb_core::appearance::Hat;
        let file = Scratch::new("wardrobe-boat");
        let (mut app, _) = ocean_app(&file);
        let press = |app: &mut App, key| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        };
        let start = app.world().resource::<GameSession>().sim_ms;
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(50));
        press(&mut app, KeyCode::KeyC);
        assert_eq!(
            app.world().resource::<UiState>().modal,
            ActiveModal::Wardrobe
        );
        app.world_mut()
            .resource_mut::<UiState>()
            .dressing
            .draft
            .worn
            .hat = Hat::Straw;
        press(&mut app, KeyCode::KeyW);
        assert_eq!(app.world().resource::<GameSession>().sim_ms, start);
        press(&mut app, KeyCode::Escape);
        assert_eq!(app.world().resource::<UiState>().modal, ActiveModal::None);
        let root = app
            .world()
            .resource::<PlayerModelStore>()
            .rig
            .as_ref()
            .unwrap()
            .root;
        let mut game = app.world_mut().resource_mut::<GameSession>();
        assert_eq!(game.player.wardrobe.worn.hat, Hat::Goggles);
        game.player.wardrobe.worn.hat = Hat::Beanie;
        app.update();
        app.update();
        assert!(app.world().get::<Transform>(root).is_none());
        let rig = app
            .world()
            .resource::<PlayerModelStore>()
            .rig
            .as_ref()
            .unwrap();
        assert_eq!(rig.look.hat, Hat::Beanie);
        assert_eq!(
            app.world().get::<Visibility>(rig.root),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn ocean_boat_rider_and_camera_follow_the_same_frame() {
        use voxorb_core::appearance::Gender;
        for gender in [Gender::Male, Gender::Female] {
            check_rowing(gender);
        }
    }

    fn check_rowing(gender: voxorb_core::appearance::Gender) {
        let file = Scratch::new("rowing");
        let (mut app, camera) = ocean_app(&file);
        app.world_mut()
            .resource_mut::<GameSession>()
            .player
            .wardrobe
            .worn
            .gender = gender;
        app.update();
        let z = app.world().resource::<GameSession>().boats[0].z;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        let mut previous = z;
        for ms in [13, 47].into_iter().cycle().take(120) {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(ms));
            app.update();
            let world = app.world();
            let boat = &world.resource::<BoatModelStore>().rigs[0];
            let player = world.resource::<PlayerModelStore>().rig.as_ref().unwrap();
            assert_eq!(player.look.gender, gender);
            let pose = |entity| *world.get::<Transform>(entity).unwrap();
            let current = world.resource::<GameSession>().boats[0].z;
            assert!(current < previous);
            assert_eq!(
                pose(camera).translation.z - crate::rowing::CAMERA_DISTANCE as f32,
                current + ROWER_EYE_Z
            );
            assert_eq!(pose(boat.root).translation.z, current);
            assert_eq!(pose(player.root).translation.z, current + SEAT.z);
            for ((arm, oar), side) in player.arms.iter().zip(boat.oars).zip(SIDES) {
                let hand =
                    (pose(arm.shoulder) * pose(arm.elbow)).transform_point(Vec3::NEG_Y * UPPER_ARM);
                let grip = pose(oar).transform_point(Vec3::X * (-side * GRIP));
                assert!((SEAT + hand).distance(grip) < 1e-5);
            }
            previous = current;
        }
        assert!(previous < z - 15.);
    }

    #[test]
    fn passenger_rides_with_the_boat_and_persists_after_the_rower_leaves() {
        let file = Scratch::new("rear-seat");
        let (mut app, _) = ocean_app(&file);
        let toggle = |app: &mut App| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyP);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
        };
        toggle(&mut app);
        assert_eq!(
            app.world().resource::<UiState>().modal,
            crate::state::ActiveModal::BoatPassenger
        );
        assert!(app.world_mut().resource_mut::<GameSession>().boats[0].invite());
        toggle(&mut app);
        let world = app.world();
        let rig = &world.resource::<BoatModelStore>().rigs[0];
        let passenger = rig.passenger.as_ref().unwrap().root;
        assert_eq!(world.get::<Parent>(passenger).unwrap().get(), rig.root);
        assert_eq!(
            world.get::<Transform>(passenger).unwrap().translation.z,
            PASSENGER_Z
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.world_mut().resource_mut::<GameSession>().manual_save = true;
        app.update();
        assert!(app
            .world()
            .resource::<GameSession>()
            .player
            .mounted_boat
            .is_none());
        let (restored, _) = GameSession::bootstrap(&file.options()).unwrap();
        assert_eq!(restored.boats[0].passenger, Some(Passenger::Companion));
        {
            let mut session = app.world_mut().resource_mut::<GameSession>();
            let s = &mut *session;
            assert!(s.boats[0].disembark(&s.world, &mut s.mobs));
            let b = &s.boats[0];
            let id = s.mobs.spawn_mob(MobKind::Goose, b.x + 2., b.y, b.z);
            assert!(s.boats[0].board_animal(&s.world, &mut s.mobs, id));
        }
        app.update();
        let world = app.world();
        assert!(world.get_entity(passenger).is_err());
        let rig = &world.resource::<BoatModelStore>().rigs[0];
        assert!(matches!(
            rig.passenger.as_ref().unwrap().who,
            Passenger::Animal {
                kind: MobKind::Goose,
                ..
            }
        ));
    }

    #[test]
    fn rowing_pauses_and_dismount_restores_the_held_tool() {
        let file = Scratch::new("rowing-pause");
        let (mut app, _) = ocean_app(&file);
        let oars = |world: &World| {
            world.resource::<BoatModelStore>().rigs[0]
                .oars
                .map(|e| *world.get::<Transform>(e).unwrap())
        };
        let idle = oars(app.world());
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(80));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyD);
        app.update();
        let turning = oars(app.world());
        assert_ne!(turning, idle);
        assert!(app
            .world()
            .resource::<PlayerModelStore>()
            .rig
            .as_ref()
            .unwrap()
            .held
            .is_none());
        app.world_mut().resource_mut::<UiState>().modal = crate::state::ActiveModal::Pause;
        app.update();
        assert_eq!(oars(app.world()), turning);
        app.world_mut().resource_mut::<UiState>().modal = crate::state::ActiveModal::None;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        app.update();
        assert_eq!(oars(app.world()), idle);
        let world = app.world();
        let player = world.resource::<PlayerModelStore>().rig.as_ref().unwrap();
        assert_eq!(player.held.unwrap().1, item::IRON_PICKAXE);
        for arm in &player.arms {
            assert_eq!(
                world.get::<Transform>(arm.elbow).unwrap().rotation,
                Quat::IDENTITY
            );
        }
    }
}
