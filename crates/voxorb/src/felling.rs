//! A detached tree is a single rigid body until its crown hits the ground.
use crate::audio::{Cue, TreeSound};
use crate::state::{GameSession, SceneMode};
use crate::voxel_render::{spawn_terrain, VoxelMaterials};
use bevy::prelude::*;
use voxorb_core::{
    block_ids::{is_leaves_block, is_log_block},
    blocks::{block_def, ItemStack},
    noise::hash3,
    trees::FelledTree,
    world::{ChunkKey, ChunkMeshData, World},
};

pub struct FallingTree {
    pivot: Vec3,
    direction: Vec3,
    height: f32,
    angle: f32,
    duration: f32,
    elapsed: f32,
    loot: Vec<(u16, u32)>,
    mesh: Option<ChunkMeshData>,
    chunks: Vec<ChunkKey>,
    entities: Vec<Entity>,
}

const SETTLE: f32 = 0.16;

impl FallingTree {
    fn cue(&self, sound: TreeSound) -> Cue {
        Cue::Tree {
            sound,
            origin: self.pivot,
            duration: self.duration,
        }
    }

    pub fn pending_loot(&self) -> impl Iterator<Item = ItemStack> + '_ {
        self.loot
            .iter()
            .map(|&(id, count)| ItemStack::new(id, count, None))
    }

    pub fn needs_remesh(&self, key: ChunkKey) -> bool {
        self.mesh.is_some() && self.chunks.contains(&key)
    }

    fn transform(&self) -> Transform {
        let t = (self.elapsed / self.duration).min(1.);
        let rebound = ((self.elapsed - self.duration) / SETTLE).clamp(0., 1.);
        let angle = self.angle * (0.08 * t + 0.92 * t.powf(2.5))
            - 0.035 * (std::f32::consts::PI * rebound).sin();
        let rotation = Quat::from_axis_angle(Vec3::Y.cross(self.direction), angle);
        Transform {
            translation: self.pivot,
            rotation,
            ..default()
        }
    }
}

fn ground_y(world: &World, p: Vec3) -> f32 {
    let x = p.x.floor() as i32;
    let z = p.z.floor() as i32;
    let y = p.y as i32;
    for h in (y - 4..=y + 4).rev() {
        let id = world.get_block_raw(x, h, z);
        if block_def(id).solid && !is_log_block(id) && !is_leaves_block(id) {
            return (h + 1) as f32;
        }
    }
    p.y
}

pub fn start(session: &mut GameSession, tree: FelledTree, harvest: bool) {
    let FelledTree {
        mut mesh,
        removed,
        pivot,
        height,
        loot,
    } = tree;
    let pivot = Vec3::from_array(pivot);
    let away = (pivot - Vec3::new(session.player.x, pivot.y, session.player.z))
        .try_normalize()
        .unwrap_or(Vec3::NEG_Z);
    let roll = hash3(
        pivot.x as i32,
        pivot.y as i32,
        pivot.z as i32,
        session.sim_ms as i32,
    ) as f32;
    let yaw = 0.46 + 0.38 * (roll * 2.).fract();
    let direction = Quat::from_rotation_y(if roll < 0.5 { yaw } else { -yaw }) * away;
    let mut chunks = Vec::new();
    let mut angle = std::f32::consts::FRAC_PI_2;
    for (x, y, z) in removed {
        let key = World::chunk_of(x, z).0;
        let key = session.world.chunk_key(key.0, key.1);
        if !chunks.contains(&key) {
            chunks.push(key);
        }
        session
            .water_sim
            .on_block_change(&mut session.world, x, y, z, session.sim_ms);
        // Project each high branch and crown cell into the plane of rotation.
        // Sample near its landing point, allowing the soft foliage to compress.
        let offset = IVec3::new(x, y, z).as_vec3() + Vec3::splat(0.5) - pivot;
        if offset.y < height * 0.38 {
            continue;
        }
        let forward = offset.dot(direction);
        let reach = forward.hypot(offset.y);
        let landing = pivot + direction * (reach - forward) + offset.with_y(0.);
        let rise = ground_y(&session.world, landing) - pivot.y;
        let contact = (rise / reach).clamp(-1., 1.).acos() - forward.atan2(offset.y);
        angle = angle.min(contact + 0.065);
    }
    // Local vertices keep the pivot fixed even far from the prime meridian.
    for buffer in [&mut mesh.opaque, &mut mesh.leaves] {
        for p in &mut buffer.positions {
            *p = (Vec3::from_array(*p) - pivot).to_array();
        }
    }
    let falling = FallingTree {
        pivot,
        direction,
        height,
        angle: angle.max(0.83),
        duration: 0.60 + 0.30 * height.sqrt(),
        elapsed: 0.,
        loot: if harvest { loot } else { Vec::new() },
        mesh: Some(mesh),
        chunks,
        entities: Vec::new(),
    };
    session.sounds.push(falling.cue(TreeSound::Crack));
    session.falling_trees.push(falling);
}

pub fn advance(session: &mut GameSession, dt: f32) {
    session.falling_trees.retain_mut(|tree| {
        let previous = tree.elapsed;
        tree.elapsed += dt;
        // Detect crossings, independent of loot. A large tick can skip the
        // entire swing, in which case only the impact is still relevant.
        let sweep = tree.duration * 0.45;
        if previous < sweep && tree.elapsed >= sweep && tree.elapsed < tree.duration {
            session.sounds.push(tree.cue(TreeSound::Crown));
        }
        if previous < tree.duration && tree.elapsed >= tree.duration {
            session.sounds.push(tree.cue(TreeSound::Impact));
            for (i, (id, count)) in tree.loot.drain(..).enumerate() {
                let distance = (tree.height * 0.28).min(3.) + i as f32 * 0.82;
                let p = tree.pivot + tree.direction * distance;
                let mut y = ground_y(&session.world, p) as i32;
                while block_def(session.world.get_block_raw(
                    p.x.floor() as i32,
                    y,
                    p.z.floor() as i32,
                ))
                .solid
                {
                    y += 1;
                }
                session
                    .drops
                    .spawn_drop(p.x, y as f32 + 0.30, p.z, id, count);
            }
        }
        tree.elapsed < tree.duration + SETTLE
    });
}

#[derive(Component)]
pub struct FallingMesh;

pub fn sync(
    mut commands: Commands,
    mut session: ResMut<GameSession>,
    mut meshes: ResMut<Assets<Mesh>>,
    mats: Res<VoxelMaterials>,
    mut rendered: Query<(Entity, &mut Transform, &mut Visibility), With<FallingMesh>>,
) {
    let visible = if session.scene == SceneMode::Surface {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for (entity, mut transform, mut visibility) in &mut rendered {
        if let Some(tree) = session
            .falling_trees
            .iter()
            .find(|t| t.entities.contains(&entity))
        {
            *transform = tree.transform();
            *visibility = visible;
        } else {
            commands.entity(entity).despawn();
        }
    }
    for tree in &mut session.falling_trees {
        if let Some(mesh) = tree.mesh.take() {
            tree.entities = spawn_terrain(&mut commands, &mut meshes, &mats, mesh, false);
            for &entity in &tree.entities {
                commands
                    .entity(entity)
                    .insert((FallingMesh, tree.transform(), visible));
            }
        }
    }
}
