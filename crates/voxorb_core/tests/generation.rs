//! Seeded surface samples from the web generator and current underground generation.
use voxorb_core::{
    galaxy::Galaxy,
    orbits::{orbit_period, rotation_period, solar_day_period},
    planets::{create_planet, Generation, PlanetTerrain, PlanetType, Richness},
    space_navigation::space_planet_position,
};

#[test]
fn seeded_bodies_and_motion_match_the_web_galaxy() {
    type Body = (
        i32,
        String,
        String,
        i32,
        i32,
        PlanetType,
        Option<Richness>,
        f64,
        f64,
        f64,
        f64,
        f64,
        f64,
    );
    let rows: Vec<Body> = serde_json::from_str(include_str!("fixtures/orbits.json")).unwrap();
    let mut g = Galaxy::with_generation(12345, Generation::Legacy);
    for (seed, sid, id, terrain, size, ty, life, year, rotation, day, x, y, z) in rows {
        if g.seed != seed {
            g = Galaxy::with_generation(seed, Generation::Legacy);
        }
        let sys = g.get_system(&sid).unwrap();
        let body = sys.find_body(&id).unwrap();
        let key = format!("{seed}/{sid}/{id}");
        assert_eq!(
            (body.seed, body.size_blocks, body.config.planet_type),
            (terrain, size, ty),
            "{key}"
        );
        if let Some(r) = life {
            assert_eq!(r, body.config.richness, "{key}");
        }
        let pos = space_planet_position(&sys, body, 83.125);
        for (label, measured, expected) in [
            ("orbit", orbit_period(&sys, body), year),
            ("rotation", rotation_period(&sys, body), rotation),
            ("day", solar_day_period(&sys, body), day),
            ("x", pos.x, x),
            ("y", pos.y, y),
            ("z", pos.z, z),
        ] {
            assert!(
                (measured - expected).abs() < 1e-6,
                "{key}/{label} = {measured}, expected {expected}"
            );
        }
    }
}

fn web_config(ty: PlanetType) -> voxorb_core::planets::PlanetConfig {
    let mut config = create_planet(ty, Richness::Normal, None);
    config.generation = Generation::Legacy;
    config
}

#[test]
fn six_planets_at_identical_coordinates() {
    type Sample = (PlanetType, i32, i32, i32, String);
    let samples: Vec<Sample> = serde_json::from_str(include_str!("fixtures/heights.json")).unwrap();
    let mut mismatch = Vec::new();
    for rows in samples.chunk_by(|a, b| a.0 == b.0) {
        let t = PlanetTerrain::new(12345, web_config(rows[0].0), Some(153600));
        for (ty, x, z, h, name) in rows {
            let col = t.column_at(*x, *z);
            if col.height != *h || col.biome_name != name {
                mismatch.push(format!(
                    "{ty:?} {x},{z} {} {} expected {h} {name}",
                    col.height, col.biome_name
                ));
            }
        }
    }
    assert!(mismatch.is_empty(), "{}", mismatch.join("\n"));
}

#[test]
fn all_planets_keep_the_base_lava_table_and_mostly_dry_deep_caves() {
    use voxorb_core::{block_ids::block, planets::LAVA_LEVEL, terrain_common::CHUNK_USIZE};
    let layer = CHUNK_USIZE * CHUNK_USIZE;
    for ty in [
        PlanetType::Life,
        PlanetType::Mineral,
        PlanetType::Ocean,
        PlanetType::Desert,
        PlanetType::Ice,
        PlanetType::Scorched,
    ] {
        let config = create_planet(ty, Richness::Normal, None);
        let terrain = PlanetTerrain::new(12345, config, Some(153_600));
        let chunk = terrain.generate_chunk(0, 0);
        assert!(chunk[..layer].iter().all(|&id| id == block::BEDROCK));
        let pool = LAVA_LEVEL as usize * layer;
        assert!(chunk[pool..pool + layer].contains(&block::LAVA), "{ty:?}");
        // Stay below the seabed, including on planets with surface lava seas.
        let deep = &chunk[11 * layer..60 * layer];
        let air = deep.iter().filter(|&&id| id == block::AIR).count();
        let lava = deep.iter().filter(|&&id| id == block::LAVA).count();
        assert!(air > 20 * lava, "{ty:?}: {air} air, {lava} lava");
    }
}

#[test]
fn isolated_lava_pools_are_rare_and_have_solid_floors_and_banks() {
    use voxorb_core::{block_ids::block, blocks::block_def, planets::LAVA_LEVEL};

    let config = create_planet(PlanetType::Life, Richness::Normal, None);
    let terrain = PlanetTerrain::new(12345, config, Some(153_600));
    let mut levels = Vec::new();
    for cz in -4..4 {
        for cx in -4..4 {
            let data = terrain.generate_chunk(cx, cz);
            let mut pool = Vec::new();
            for (i, &id) in data
                .iter()
                .enumerate()
                .skip((LAVA_LEVEL as usize + 1) * 256)
            {
                if id != block::LAVA {
                    continue;
                }
                let (x, z) = (i % 16, i / 16 % 16);
                assert!((1..15).contains(&x) && (1..15).contains(&z));
                for j in [i - 1, i + 1, i - 16, i + 16, i - 256] {
                    assert!(data[j] == block::LAVA || block_def(data[j]).solid);
                }
                pool.push(i);
            }
            if let Some(&last) = pool.last() {
                let level = last / 256;
                assert!((5..=48).contains(&pool.len()));
                assert!(level - pool[0] / 256 <= 2);
                assert!(pool.iter().any(|&i| data[i + 256] == block::AIR));
                levels.push(level);
            }
        }
    }
    assert!((2..=8).contains(&levels.len()), "{levels:?}");
    assert!(levels.iter().any(|&y| y < 50));
    assert!(levels.iter().any(|&y| y > 69));
}

#[test]
fn several_wide_entrances_are_visible_near_spawn_across_seeds() {
    use std::collections::HashSet;
    use voxorb_core::{
        block_ids::{block, is_plant_block, is_sapling_block},
        planets::{HOME_X, HOME_Z},
    };

    for seed in [12345, 88888, -42] {
        let galaxy = Galaxy::new(seed);
        let home = galaxy.home_system().find_body("p2").unwrap();
        let t = PlanetTerrain::new(home.seed, home.config, Some(home.size_blocks));
        let mut openings = HashSet::new();
        for cz in -5..=5 {
            for cx in -5..=5 {
                let chunk = t.generate_chunk(cx, cz);
                for column in 0..256 {
                    let x = cx * 16 + column % 16;
                    let z = cz * 16 + column / 16;
                    let col = t.column_at(x, z);
                    let i = (col.height * 256 + column) as usize;
                    if chunk[i] != block::AIR {
                        continue;
                    }
                    assert_eq!(col.under_water_depth, 0);
                    assert!(!col.has_ice_cap && col.height > t.config.sea_level);
                    assert!((x - HOME_X).abs().max((z - HOME_Z).abs()) > 8);
                    let above = chunk[i + 256];
                    assert!(
                        !is_plant_block(above)
                            && !is_sapling_block(above)
                            && above != block::SNOW_LAYER
                    );
                    openings.insert((x, z));
                }
            }
        }
        // Count each continuous opening once, even across chunk borders.
        let mut mouths = 0;
        while let Some(&start) = openings.iter().next() {
            let mut pending = vec![start];
            let mut area = 0;
            while let Some((x, z)) = pending.pop() {
                if openings.remove(&(x, z)) {
                    area += 1;
                    pending.extend([(x - 1, z), (x + 1, z), (x, z - 1), (x, z + 1)]);
                }
            }
            mouths += usize::from(area >= 32);
        }
        assert!(mouths >= 3, "seed {seed}: {mouths} entrances");
    }
}

#[test]
fn survival_players_can_walk_from_daylight_into_the_tunnel_network() {
    use voxorb_core::{
        block_ids::block,
        player::{MoveInput, PlayerState},
        world::World,
    };

    // Steer from the uncut rim. No jumping, mining, flight or fall damage.
    for (generation, route) in [
        (
            Generation::CURRENT,
            &[(18, -20), (10, -28), (3, -31), (-7, -34), (-16, -37)][..],
        ),
        (
            Generation::CURRENT,
            &[(-48, -27), (-53, -41), (-53, -61), (-53, -68)],
        ),
        (
            Generation::Legacy,
            &[(53, 50), (46, 57), (34, 63), (19, 71)],
        ),
    ] {
        let galaxy = Galaxy::with_generation(12345, generation);
        let home = galaxy.home_system().find_body("p2").unwrap();
        let mut world = World::new(PlanetTerrain::new(
            home.seed,
            home.config,
            Some(home.size_blocks),
        ));
        let (x, z) = route[0];
        let (sx, sy, sz) = world.find_teleport_landing(x, z);
        assert_eq!(sy, (world.terrain.height_at(x, z) + 1) as f32);
        let mut player = PlayerState::new([sx, sy, sz]);
        player.on_ground = true;
        for &(tx, tz) in &route[1..] {
            let ((cx, cz), ..) = World::chunk_of(tx, tz);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    world.ensure_chunk(cx + dx, cz + dz);
                }
            }
            let input = MoveInput {
                forward: 1.,
                ..Default::default()
            };
            for frame in 0..=240 {
                let dx = tx as f32 + 0.5 - player.x;
                let dz = tz as f32 + 0.5 - player.z;
                if dx.hypot(dz) < 0.7 {
                    break;
                }
                assert!(frame < 240, "blocked on approach to {tx},{tz}");
                player.yaw = (-dx).atan2(-dz);
                player.step_physics(&world, input, 1. / 60.);
            }
        }
        for _ in 0..45 {
            player.step_physics(&world, MoveInput::default(), 1. / 60.);
        }
        let [x, y, z] = [player.x, player.y, player.z].map(|v| v.floor() as i32);
        assert!(player.on_ground && player.hp == player.max_hp);
        assert!(player.y <= sy - 12.0 && world.terrain.height_at(x, z) - y >= 16);
        assert_eq!(world.get_block_raw(x, y, z), block::AIR);
        assert_eq!(world.get_block_raw(x, y + 1, z), block::AIR);
        assert!(
            has_passage(&world, (x, y, z), |(_, py, _)| py <= 40),
            "dead end below {route:?}"
        );
    }
}

#[test]
fn two_block_high_passages_join_shallow_caves_to_the_deep_lake() {
    use voxorb_core::{block_ids::block, blocks::block_def, world::World};

    let galaxy = Galaxy::new(12345);
    let home = galaxy.home_system().find_body("p2").unwrap();
    let mut world = World::new(PlanetTerrain::new(
        home.seed,
        home.config,
        Some(home.size_blocks),
    ));
    for cz in -4..=0 {
        for cx in 0..=1 {
            world.ensure_chunk(cx, cz);
        }
    }
    // A tall chamber opens onto a rock ledge beside the lava pool.
    assert_eq!(world.get_block_raw(8, 10, 8), block::LAVA);
    assert!(block_def(world.get_block_raw(13, 10, 10)).solid);
    assert!((11..=40).all(|y| world.get_block_raw(13, y, 10) == block::AIR));

    assert!(has_passage(&world, (6, 95, -29), |p| p == (13, 11, 10)));
}

// Only count face-adjacent air with headroom in loaded chunks, including
// shafts that may require climbing or flying beyond the walkable entrance.
fn has_passage(
    world: &voxorb_core::world::World,
    start: (i32, i32, i32),
    reached: impl Fn((i32, i32, i32)) -> bool,
) -> bool {
    use std::collections::HashSet;
    use voxorb_core::{block_ids::block, world::World};
    let mut visited = HashSet::new();
    let mut pending = vec![start];
    while let Some((x, y, z)) = pending.pop() {
        if !(11..=start.1).contains(&y)
            || !world.chunks.contains_key(&World::chunk_of(x, z).0)
            || !visited.insert((x, y, z))
            || world.get_block_raw(x, y, z) != block::AIR
            || world.get_block_raw(x, y + 1, z) != block::AIR
        {
            continue;
        }
        if reached((x, y, z)) {
            return true;
        }
        pending.extend([
            (x - 1, y, z),
            (x + 1, y, z),
            (x, y - 1, z),
            (x, y + 1, z),
            (x, y, z - 1),
            (x, y, z + 1),
        ]);
    }
    false
}

#[test]
fn small_coal_patches_reach_the_ridge_surface_and_open_ramps() {
    use voxorb_core::{block_ids::block, world::World};

    let galaxy = Galaxy::new(12345);
    let home = galaxy.home_system().find_body("p2").unwrap();
    let mut world = World::new(PlanetTerrain::new(
        home.seed,
        home.config,
        Some(home.size_blocks),
    ));
    // A patch on the bare ridge south of spawn straddles the chunk edge.
    world.ensure_chunk(1, 6);
    world.ensure_chunk(0, 6);
    for x in 15..=16 {
        for z in 103..=104 {
            let col = world.terrain.column_at(x, z);
            assert_eq!(col.biome_name, "岩岭");
            assert_eq!(col.surface_block, block::COAL_ORE);
            assert_eq!(world.get_block_raw(x, col.height, z), block::COAL_ORE);
            assert_eq!(world.get_block_raw(x, col.height + 1, z), block::AIR);
        }
    }

    // The northern entrance exposes coal before the ramp passes under the arch.
    world.ensure_chunk(0, -2);
    for x in 7..=8 {
        let ground = world.terrain.height_at(x, -25);
        assert!(ground > 121);
        assert_eq!(world.get_block_raw(x, 121, -25), block::COAL_ORE);
        assert!((122..=ground).all(|y| world.get_block_raw(x, y, -25) == block::AIR));
    }
}

#[test]
fn coal_on_cave_walls_across_chunk_edges_respects_planet_type() {
    use voxorb_core::{block_ids::block, world::World};

    // Generate the wall first. Only the face across the chunk edge borders the cut.
    for (ty, seed, (x, y, z), (nx, nz), expected) in [
        (
            PlanetType::Life,
            88888,
            (496, 106, -370),
            (495, -370),
            block::COAL_ORE,
        ),
        (
            PlanetType::Mineral,
            12345,
            (-177, 142, -84),
            (-176, -84),
            block::STONE,
        ),
        (
            PlanetType::Scorched,
            12345,
            (-429, 137, -225),
            (-429, -224),
            block::STONE,
        ),
    ] {
        let config = create_planet(ty, Richness::Normal, None);
        let mut world = World::new(PlanetTerrain::new(seed, config, Some(153_600)));
        let ((cx, cz), ..) = World::chunk_of(x, z);
        world.ensure_chunk(cx, cz);
        assert_eq!(world.get_block_raw(x, y, z), expected, "{ty:?}");
        assert_ne!(world.get_block_raw(x, y + 1, z), block::AIR);
        let ((cx, cz), ..) = World::chunk_of(nx, nz);
        world.ensure_chunk(cx, cz);
        let ground = world.terrain.height_at(nx, nz);
        assert!(ground >= y);
        assert!((y..=ground).all(|h| world.get_block_raw(nx, h, nz) == block::AIR));
    }
}

#[test]
fn mineral_and_scorched_planets_have_no_natural_coal_in_either_layer() {
    use voxorb_core::block_ids::block::{COAL_ORE, DEEPSLATE_COAL_ORE};

    for ty in [PlanetType::Mineral, PlanetType::Scorched] {
        let config = create_planet(ty, Richness::Normal, None);
        let terrain = PlanetTerrain::new(12345, config, Some(153_600));
        // Include both sides of known entrances as well as underground ore fields.
        for (cx, cz) in [(0, 0), (-12, -6), (-11, -6), (-27, -15), (-27, -14)] {
            let chunk = terrain.generate_chunk(cx, cz);
            assert!(!chunk.contains(&COAL_ORE), "{ty:?} / {cx},{cz}");
            assert!(!chunk.contains(&DEEPSLATE_COAL_ORE), "{ty:?} / {cx},{cz}");
        }
    }
}

#[test]
fn life_diamonds_stop_at_y_60() {
    use voxorb_core::{block_ids::block, terrain_common::CHUNK_USIZE};

    let config = create_planet(PlanetType::Life, Richness::Normal, None);
    let terrain = PlanetTerrain::new(12345, config, Some(153_600));
    let mut highest = None;
    for cz in -3..3 {
        for cx in -3..3 {
            let chunk = terrain.generate_chunk(cx, cz);
            let (layers, _) = chunk.as_chunks::<{ CHUNK_USIZE * CHUNK_USIZE }>();
            for (y, layer) in layers.iter().enumerate() {
                assert!(!layer.contains(&block::DIAMOND_ORE));
                if layer.contains(&block::DEEPSLATE_DIAMOND_ORE) {
                    highest = highest.max(Some(y));
                }
            }
        }
    }
    assert_eq!(highest, Some(60));
}

#[test]
fn ore_counts_and_positions_are_stable_on_all_six_planet_types() {
    use voxorb_core::block_ids::block::*;
    let ores = [
        COAL_ORE,
        IRON_ORE,
        GOLD_ORE,
        DIAMOND_ORE,
        DEEPSLATE_COAL_ORE,
        DEEPSLATE_IRON_ORE,
        DEEPSLATE_GOLD_ORE,
        DEEPSLATE_DIAMOND_ORE,
        COPPER_ORE,
        ALUMINUM_ORE,
        DEEPSLATE_COPPER_ORE,
        DEEPSLATE_ALUMINUM_ORE,
    ];
    type Veins = (PlanetType, i32, i32, [u32; 12], [u32; 12]);
    // The Life sample at (-16, 40) is a riverbed with caves even on the legacy map.
    let samples: Vec<Veins> = serde_json::from_str(include_str!("fixtures/ores.json")).unwrap();
    let mut mismatch = Vec::new();
    for (ty, cx, cz, counts, positions) in samples {
        let terrain = PlanetTerrain::new(12345, web_config(ty), Some(153600));
        let chunk = terrain.generate_chunk(cx, cz);
        let mut actual = [0u32; 12];
        let mut indices = [0u32; 12];
        for (i, &id) in chunk.iter().enumerate() {
            if let Some(slot) = ores.iter().position(|&v| v == id) {
                actual[slot] += 1;
                indices[slot] = indices[slot].wrapping_mul(31).wrapping_add(i as u32);
            }
        }
        if actual != counts || indices != positions {
            mismatch.push(format!("{ty:?}/{cx}/{cz}: {actual:?} vs {counts:?}"));
        }
    }
    assert!(mismatch.is_empty(), "{}", mismatch.join("\n"));
}
