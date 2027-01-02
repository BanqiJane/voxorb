//! Hearts rise on the first bite. One stays while waiting, three while paired.
use super::{sculpt::Sculpt, EntityRenderAssets, GameSession, SceneMode};
use crate::voxel_render::MainCamera;
use bevy::{pbr::NotShadowCaster, prelude::*};

pub(super) fn heart() -> Mesh {
    let mut model = Sculpt::default();
    for side in [-1., 1.] {
        model.block([side * 5., 6., 0.], [7., 4., 3.], 0xff6679);
    }
    for (i, width) in [21., 21., 17., 12., 7., 3.].into_iter().enumerate() {
        let color = if i < 3 { 0xf22c52 } else { 0xc81646 };
        model.block([0., 3. - 2.3 * i as f32, 0.], [width, 2.4, 3.], color);
    }
    model.block([-5., 5., 1.55], [3., 3., 0.4], 0xfff4de);
    model.build()
}

pub(super) fn sync_hearts(
    mut commands: Commands,
    assets: Res<EntityRenderAssets>,
    game: Res<GameSession>,
    cameras: Query<&Transform, With<MainCamera>>,
    mut entities: Local<Vec<Entity>>,
) {
    let mut used = 0;
    if let Ok(camera) = cameras.get_single() {
        if game.scene == SceneMode::Surface {
            for m in &game.mobs.mobs {
                if m.breeding.ready <= 0. || (m.x - game.player.x).hypot(m.z - game.player.z) > 32.
                {
                    continue;
                }
                let center = Vec3::new(m.x, m.y + m.spec().height + 0.25, m.z);
                let paired = m.breeding.paired();
                let pulse = if paired { 0. } else { m.bite_pose() };
                let count = if paired || pulse > 0. { 3 } else { 1 };
                for i in 0..count {
                    let t = ((game.simulation_seconds % 100.) as f32
                        + (m.id % 7) as f32
                        + i as f32 * 1.8)
                        * 4.;
                    let mut x = [0., -0.24, 0.24][i] + 0.035 * t.sin();
                    let mut y = if i == 0 { 0.18 } else { 0. } + 0.07 * t.cos();
                    let mut scale = if i == 0 { 1. } else { 0.72 } + t.sin() * 0.10;
                    if pulse > 0. {
                        if i == 0 {
                            scale += 0.2 * pulse;
                        } else {
                            let bite = m.bite_progress();
                            x *= 0.65 + bite;
                            y += 0.56 * bite;
                            scale *= pulse;
                        }
                    }
                    let pose =
                        Transform::from_translation(center + camera.rotation * Vec3::new(x, y, 0.))
                            .with_rotation(camera.rotation)
                            .with_scale(Vec3::splat(scale));
                    if let Some(&id) = entities.get(used) {
                        commands.entity(id).insert(pose);
                    } else {
                        entities.push(
                            commands
                                .spawn((
                                    Mesh3d(assets.heart.clone()),
                                    MeshMaterial3d(assets.heart_material.clone()),
                                    pose,
                                    NotShadowCaster,
                                ))
                                .id(),
                        );
                    }
                    used += 1;
                }
            }
        }
    }
    for id in entities.drain(used..) {
        commands.entity(id).despawn();
    }
}
