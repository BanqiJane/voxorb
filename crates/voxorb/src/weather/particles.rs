//! World-space precipitation, depth-tested against the scene. One unlit mesh
//! batches all drops, flakes, impacts and the lightning bolt.
use crate::{
    state::{GameSession, GameSettings, SceneMode},
    voxel_render::MainCamera,
};
use bevy::{
    pbr::{NotShadowCaster, NotShadowReceiver},
    prelude::*,
    render::{
        mesh::Indices,
        render_asset::RenderAssetUsages,
        render_resource::{AsBindGroup, PrimitiveTopology, ShaderRef},
        view::NoFrustumCulling,
    },
};
use voxorb_core::{
    block_ids::block,
    blocks::block_def,
    noise::hash3,
    voyage::GraphicsQuality,
    world::{Chunk, World as VoxelWorld},
};

#[derive(Component)]
pub(super) struct Precipitation;

pub(super) const SHADER: Handle<Shader> =
    Handle::weak_from_u128(0x9ca1_e920_55d7_4220_8732_da47_24b2_e3cc);

#[derive(Asset, TypePath, AsBindGroup, Clone)]
pub(super) struct PrecipitationMaterial {}

impl Material for PrecipitationMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    // Sort after the sky composite without biasing the hardware depth test.
    fn depth_bias(&self) -> f32 {
        2_000_000.
    }
}

pub(super) fn setup(mut commands: Commands, mut mats: ResMut<Assets<PrecipitationMaterial>>) {
    commands.spawn((
        Precipitation,
        Mesh3d::default(),
        MeshMaterial3d(mats.add(PrecipitationMaterial {})),
        Visibility::Hidden,
        NotShadowCaster,
        NotShadowReceiver,
        NoFrustumCulling,
    ));
}

// Skylight alone would let precipitation fall through glass. Sample the
// actual column, including player edits and reflected polar chart images.
fn roof(world: &VoxelWorld, x: i32, z: i32) -> Option<f32> {
    let (x, z) = world.canonical_xz(x, z);
    let (key, lx, lz) = VoxelWorld::chunk_of(x, z);
    let chunk = world.chunks.get(&key)?;
    for y in (0..=chunk.max_y as usize).rev() {
        let id = chunk.data[Chunk::idx(lx, y, lz)];
        if id != block::AIR {
            let def = block_def(id);
            if def.solid || def.liquid || def.foliage {
                return Some(y as f32 + 1.);
            }
        }
    }
    Some(0.)
}

#[derive(Default)]
struct Batch {
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
    bolt_start: Option<usize>,
}

impl Batch {
    fn quad(&mut self, a: Vec3, b: Vec3, side: Vec3, color: Vec4) {
        let i = self.positions.len() as u32;
        self.positions
            .extend([a - side, a + side, b + side, b - side].map(|v| v.to_array()));
        self.colors.extend([color.to_array(); 4]);
        self.indices.extend([
            i,
            i + 1,
            i + 2,
            i,
            i + 2,
            i + 3,
            i + 2,
            i + 1,
            i,
            i + 3,
            i + 2,
            i,
        ]);
    }

    fn mesh(self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        );
        let mut uv = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]].repeat(self.positions.len() / 4);
        // Keep the ends of adjacent lightning segments connected.
        if let Some(start) = self.bolt_start {
            for v in &mut uv[start..] {
                v[1] = 0.;
            }
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_NORMAL,
            vec![[0., 1., 0.]; self.positions.len()],
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        mesh.insert_indices(Indices::U32(self.indices));
        mesh
    }

    fn bolt(&mut self, top: Vec3, bottom: Vec3, side: Vec3, strike: i32, flash: f32) {
        self.bolt_start = Some(self.positions.len());
        let mut a = top;
        for i in 1..=24 {
            let jitter = hash3(i, 17, 2, strike) as f32 - 0.5;
            let t = i as f32 / 24.;
            let b = top.lerp(bottom, t) + side * (jitter * 3.2 + (t * 9.).sin() * 2.8);
            self.quad(a, b, side * 0.66, Vec4::new(0.47, 0.61, 1., 0.44 * flash));
            self.quad(a, b, side * 0.15, Vec4::new(1., 1., 1., flash));
            if i % 6 == 2 {
                let mut branch = a;
                for j in 1..=5 {
                    let turn = hash3(i, j, 7, strike) as f32 - 0.5;
                    let tip = branch + side * (jitter.signum() * 1.45 + turn * 2.6) - Vec3::Y * 1.4;
                    self.quad(
                        branch,
                        tip,
                        side * 0.074,
                        Vec4::new(0.85, 0.91, 1., flash * 0.85),
                    );
                    branch = tip;
                }
            }
            a = b;
        }
    }
}

pub(super) fn render(
    s: Res<GameSession>,
    settings: Res<GameSettings>,
    camera: Single<(&MainCamera, &Transform)>,
    mut effect: Single<(&mut Mesh3d, &mut Visibility), With<Precipitation>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut strike_pos: Local<Option<(i32, Vec3)>>,
) {
    let (view, tf) = *camera;
    let (mesh, visibility) = &mut *effect;
    let weather = s.weather;
    let eye = tf.translation;
    let ceiling = weather.regime.deck().x + 4.;
    if s.scene != SceneMode::Surface
        || weather.precipitation < 0.015
        || view.underground >= 1.
        || s.player.eye_in_water
        || s.player.eye_in_lava
        || eye.y > ceiling + 12.
    {
        **visibility = Visibility::Hidden;
        return;
    }
    let mut batch = Batch::default();
    let right = tf.right().as_vec3();
    let up = tf.up().as_vec3();
    let snow = weather.snow;
    let speed = if snow { 2.6 } else { 23. };
    let time = s.simulation_seconds;
    let (count, radius) = match settings.quality {
        GraphicsQuality::Low => (1150, 11.),
        GraphicsQuality::Medium => (2350, 14.),
        GraphicsQuality::High => (3900, 17.),
    };
    let downpour = weather.downpour();
    let count = count + (count as f32 * 0.88 * downpour) as i32;
    let tint = if snow {
        Vec3::new(0.94, 0.97, 1.)
    } else {
        Vec3::new(0.61, 0.76, 0.96)
    } * (0.22 + 0.78 * s.sun_factor + weather.flash * 0.44);
    let wind = weather.wind * if snow { 0.61 } else { 1. };
    // Integrate the steady component separately from the bounded gusts so
    // wind changes never multiply a long-running world's absolute clock.
    let drift = Vec2::new(
        (-time * if snow { 1. } else { 1.7 }).rem_euclid(2. * radius as f64) as f32,
        0.,
    );
    let mut heights = std::collections::HashMap::new();
    for i in 0..count {
        let rand = |channel| hash3(i, channel, 14, s.current_body.seed) as f32;
        let fall = (time * speed * (0.88 + 0.24 * rand(1) as f64)).rem_euclid(24.) as f32;
        let y = eye.y + (24. * rand(2) - fall - eye.y + 12.).rem_euclid(24.) - 12.;
        if y >= ceiling {
            continue;
        }
        let gust = (time * 1.7 + rand(3) as f64 * 6.).sin() as f32;
        let mut motion = drift + wind * gust * 0.36;
        if !snow {
            // Advect along the streak as it falls. Reset the displacement
            // above the camera where the drop has already faded out.
            let flight = (eye.y + 12. - y) / speed as f32;
            let driven = wind * (flight + gust * 0.045);
            motion = motion.lerp(driven, weather.regime.cyclone.weight);
        }
        let pos = Vec2::new(rand(4), rand(5)) * 2. * radius + motion;
        let dx = (pos.x - eye.x + radius).rem_euclid(2. * radius) - radius;
        let dz = (pos.y - eye.z + radius).rem_euclid(2. * radius) - radius;
        let distance = dx.hypot(dz);
        if distance >= radius || distance < 0.70 {
            continue;
        }
        let p = Vec3::new(eye.x + dx, y, eye.z + dz);
        let col = (p.x.floor() as i32, p.z.floor() as i32);
        let Some(floor) = *heights
            .entry(col)
            .or_insert_with(|| roof(&s.world, col.0, col.1))
        else {
            continue;
        };
        if y < floor {
            continue;
        }
        let fade = ((radius - distance) * 0.30).min(1.) * (12. - (y - eye.y).abs()).min(1.);
        let alpha = weather.precipitation * fade * (1. - view.underground);
        if snow {
            let size = (0.015 + rand(6) * 0.021) * (1. + distance * 0.045);
            let axis = (up + right * gust * 0.6) * size;
            batch.quad(
                p - axis,
                p + axis,
                (right - up * gust * 0.6) * size * 0.82,
                tint.extend(alpha),
            );
        } else {
            let trail = Vec3::new(-wind.x, speed as f32, -wind.y)
                * (0.013 + 0.008 * rand(6))
                * (distance * 0.36).min(1.);
            let opacity = 0.62 + 0.22 * downpour;
            let width = 0.014 + 0.006 * downpour * rand(7);
            batch.quad(p, p + trail, right * width, tint.extend(alpha * opacity));
            if y - floor < 0.85 {
                let hit = Vec3::new(p.x, floor + 0.025, p.z);
                batch.quad(
                    hit,
                    hit + up * 0.05,
                    right * 0.085,
                    tint.extend(alpha * 0.78),
                );
            }
        }
    }
    if weather.flash > 0.02 {
        if strike_pos.is_none_or(|(id, _)| id != weather.strike) {
            let heading = tf.forward().xz().normalize_or(Vec2::NEG_Y);
            let center = eye.xz()
                + heading * 47.
                + right.xz()
                    * (hash3(weather.strike, 3, 7, s.current_body.seed) as f32 - 0.5)
                    * 42.;
            *strike_pos = Some((weather.strike, Vec3::new(center.x, ceiling + 3., center.y)));
        }
        let (_, top) = strike_pos.unwrap();
        let ground = s
            .world
            .terrain
            .height_at(top.x.floor() as i32, top.z.floor() as i32);
        batch.bolt(
            top,
            Vec3::new(top.x, ground as f32, top.z),
            right,
            weather.strike,
            weather.flash,
        );
    }
    if batch.positions.is_empty() {
        **visibility = Visibility::Hidden;
    } else {
        mesh.0 = meshes.add(batch.mesh());
        **visibility = Visibility::Visible;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::{
        planets::{create_planet, PlanetTerrain, PlanetType, Richness},
        terrain_common::CHUNK_VOLUME,
    };

    #[test]
    fn precipitation_stops_at_glass_and_follows_roof_edits() {
        let config = create_planet(PlanetType::Life, Richness::Normal, None);
        let mut world = VoxelWorld::new(PlanetTerrain::new(12345, config, Some(153600)));
        assert_eq!(roof(&world, 2, 3), None);
        world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
        world.set_block(2, 103, 3, block::WATER, 0);
        world.set_block(2, 126, 3, block::GLASS, 0);
        assert_eq!(roof(&world, 2, 3), Some(127.));
        assert_eq!(roof(&world, 153602, 3), Some(127.));
        world.set_block(2, 126, 3, block::AIR, 0);
        assert_eq!(roof(&world, 2, 3), Some(104.));
    }
}
