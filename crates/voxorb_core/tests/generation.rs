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
fn two_block_high_passages_join_shallow_caves_to_the_deep_lake() {
    use std::collections::HashSet;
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

    // Bound the search to loaded chunks. Only face-adjacent air with headroom
    // counts, including shafts that may require climbing or flying.
    let mut visited = HashSet::new();
    let mut pending = vec![(6, 95, -29)];
    while let Some((x, y, z)) = pending.pop() {
        if !(0..32).contains(&x)
            || !(11..=95).contains(&y)
            || !(-64..16).contains(&z)
            || !visited.insert((x, y, z))
            || world.get_block_raw(x, y, z) != block::AIR
            || world.get_block_raw(x, y + 1, z) != block::AIR
        {
            continue;
        }
        if (x, y, z) == (13, 11, 10) {
            return;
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
    panic!("the shallow cave no longer connects to the shore of the deep lake");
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
