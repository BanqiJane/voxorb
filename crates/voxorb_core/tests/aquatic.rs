use voxorb_core::{
    block_ids::{block, is_water, item, waterlogged},
    galaxy::Galaxy,
    mobs::{mob_spec, FishSpecies, MobKind, MobManager, TADPOLE_GROWTH_SECONDS},
    planets::{create_planet, ClimateZone, PlanetTerrain, PlanetType, Richness, WaterBody},
    player::{MoveInput, PlayerState, SwimMode},
    shapes::BlockAccess,
    terrain_common::CHUNK_VOLUME,
    water::{fluid_corner_heights, WaterSim},
    world::{Chunk, World},
};

fn home() -> World {
    let g = Galaxy::new(12345);
    let b = g.home_system().find_body("p2").unwrap();
    World::new(PlanetTerrain::new(b.seed, b.config, Some(b.size_blocks)))
}

#[test]
fn native_fish_and_loaded_water_in_each_climate() {
    use ClimateZone::*;
    use WaterBody::*;
    let mut world = home();
    let mut species = std::collections::HashSet::new();
    for (x, z, habitat, band) in [
        (192, 0, Fresh, Tropical),
        (-3954, 35214, Fresh, Temperate),
        (8027, 73400, Fresh, Frigid),
        (-300, -724, Marine, Tropical),
        (16, 36000, Marine, Temperate),
        (16, 60000, Marine, Frigid),
    ] {
        let col = world.terrain.column_at(x, z);
        assert_eq!(col.water_body(), Some(habitat));
        assert_eq!(col.climate, band);
        let pair = FishSpecies::native(habitat, band);
        species.extend(pair);
        let ((cx, cz), _, _) = World::chunk_of(x, z);
        for i in cx - 1..=cx + 1 {
            for j in cz - 1..=cz + 1 {
                world.ensure_chunk(i, j);
            }
        }
        let mut mobs = MobManager::new(345);
        let mut p = PlayerState::new([x as f32, 106., z as f32]);
        mobs.initial_spawn(&world, p.x, p.z);
        assert!(
            mobs.mobs
                .iter()
                .any(|m| matches!(m.kind,MobKind::Fish(f) if pair.contains(&f))),
            "{x} {z}"
        );
        for m in &mobs.mobs {
            if let MobKind::Fish(f) = m.kind {
                let c = world
                    .terrain
                    .column_at(m.x.floor() as i32, m.z.floor() as i32);
                assert!(FishSpecies::native(c.water_body().unwrap(), c.climate).contains(&f));
                let (lo, hi) = c.water_bounds();
                assert!((lo..=hi).contains(&(m.y.floor() as i32)));
            }
        }
        let original = mobs.mobs.clone();
        mobs.spawn_passive = false;
        for _ in 0..50 {
            mobs.update(&world, &mut p, false, 0.05);
            for m in &mobs.mobs {
                if matches!(m.kind, MobKind::Fish(_)) {
                    assert!(is_water(world.get_block(
                        m.x.floor() as i32,
                        m.y.floor() as i32,
                        m.z.floor() as i32
                    )));
                }
            }
        }
        assert!(mobs
            .mobs
            .iter()
            .zip(original)
            .any(|(m, old)| matches!(m.kind, MobKind::Fish(_))
                && (m.x - old.x).hypot(m.z - old.z) > 0.6));
    }
    assert_eq!(species.len(), 12);
}

#[test]
fn natural_grasses_mix_both_heights_and_respect_saved_cuts() {
    let mut world = home();
    for (id, medium, cx, cz) in [
        (block::TALL_GRASS, block::AIR, 37, 42),
        (block::WATER_GRASS, block::WATER, 12, 0),
        (block::WATER_GRASS, block::WATER, -19, -46),
    ] {
        let mut heights = [0; 2];
        for key in [(cx, cz), (cx + 1, cz), (cx, cz - 1), (cx - 1, cz)] {
            let mut chunk = world.terrain.generate_chunk(key.0, key.1);
            let mut cut = None;
            for i in 256..chunk.len() - 512 {
                if chunk[i] != id || chunk[i - 256] == id {
                    continue;
                }
                assert!(voxorb_core::blocks::has_support(id, chunk[i - 256]));
                let double = chunk[i + 256] == id;
                heights[usize::from(double)] += 1;
                if double {
                    assert_ne!(chunk[i + 512], id);
                    cut = Some(i);
                }
            }
            if let Some(i) = cut {
                let local = ((i % 16) as u8, (i / 256) as u16, (i / 16 % 16) as u8);
                let mut built = chunk.data.clone();
                world
                    .edits
                    .entry(key)
                    .or_default()
                    .insert(local, block::STONE);
                world.apply_chunk_edits(key, &mut built);
                assert_eq!(built[i + 256], medium);
                world.edits.entry(key).or_default().insert(local, medium);
                world.apply_chunk_edits(key, &mut chunk.data);
                assert_eq!(chunk[i + 256], medium);
            }
        }
        assert!(
            heights.iter().all(|&n| n > 0),
            "{id} at {cx},{cz}: {heights:?}"
        );
    }
}

#[test]
fn natural_sediments_reefs_and_roots() {
    let mut world = home();
    let mut river = [0; 256];
    for cx in 7..=12 {
        for cz in -5..=0 {
            world.ensure_chunk(cx, cz);
            for &b in &world.chunks[&(cx, cz)].data {
                river[b as usize] += 1;
            }
        }
    }
    for id in [
        block::CLAY,
        block::SILT,
        block::WATER_GRASS,
        block::WATER_HYACINTH,
    ] {
        assert!(river[id as usize] > 0, "missing {id}");
    }
    assert_eq!(
        river[block::KELP as usize] + river[block::CORAL as usize],
        0
    );
    let mut reef = [0; 256];
    let (cx, cz) = (-19, -46);
    world.ensure_chunk(cx, cz);
    for x in cx * 16..cx * 16 + 16 {
        for z in cz * 16..cz * 16 + 16 {
            let c = world.terrain.column_at(x, z);
            let (lo, hi) = c.water_bounds();
            assert!(matches!(
                world.get_block(x, lo - 1, z),
                block::SAND | block::GRAVEL | block::STONE
            ));
            for y in lo..=hi {
                let b = world.get_block(x, y, z);
                assert!(is_water(b));
                if waterlogged(b) && y != lo {
                    assert!(b == block::KELP || (b == block::WATER_GRASS && y == lo + 1));
                    assert_eq!(world.get_block(x, y - 1, z), b);
                }
                reef[b as usize] += 1;
            }
        }
    }
    for id in [
        block::WATER_GRASS,
        block::KELP,
        block::CORAL,
        block::FAN_CORAL,
    ] {
        assert!(reef[id as usize] > 0, "missing {id}");
    }
    assert_eq!(reef[block::WATER_HYACINTH as usize], 0);
}

fn pool() -> World {
    let mut w = home();
    let mut data = vec![block::AIR; CHUNK_VOLUME];
    let sea = w.terrain.config.sea_level as usize;
    for x in 0..16 {
        for z in 0..16 {
            for y in sea - 6..=sea {
                data[Chunk::idx(x, y, z)] = if x >= 12 || y == sea - 6 {
                    block::SAND
                } else {
                    block::WATER
                };
            }
        }
    }
    w.insert_generated_chunk((0, 0), data);
    w
}

#[test]
fn a_turtle_must_reach_dry_sand_and_returns_to_the_sea_after_one_egg() {
    let mut world = pool();
    let sea = world.terrain.config.sea_level;
    let mut p = PlayerState::new([1., 106., 1.]);
    for sand in [false, true] {
        world.set_block(12, sea, 8, if sand { block::SAND } else { block::STONE }, 0);
        let mut mobs = MobManager::new(7);
        mobs.spawn_passive = false;
        mobs.spawn_mob(MobKind::SeaTurtle, 7.5, sea as f32 - 2., 8.5);
        mobs.mobs[0].egg_timer = 0.;
        let mut eggs = 0;
        for _ in 0..if sand { 300 } else { 80 } {
            for (x, y, z, id, n) in mobs.update(&world, &mut p, false, 0.05) {
                assert_eq!(id, item::TURTLE_EGG);
                assert!(mobs.mobs[0].on_ground);
                assert_eq!(
                    world.get_block(x as i32, y as i32 - 1, z as i32),
                    block::SAND
                );
                eggs += n;
            }
        }
        assert_eq!(eggs, u32::from(sand));
        let m = &mobs.mobs[0];
        if sand {
            assert!(m.x < 11., "turtle stranded at {}", m.x);
        }
        assert!(is_water(world.get_block(
            m.x.floor() as i32,
            m.y.floor() as i32,
            m.z.floor() as i32
        )));
    }
}

#[test]
fn kelp_is_source_water_for_physics_light_mesh_and_detachment() {
    let mut w = pool();
    let y = w.terrain.config.sea_level;
    let mesh = w.build_chunk_mesh(0, 0, 1.).unwrap();
    for h in y - 5..=y {
        w.set_block(8, h, 8, block::KELP, 0);
    }
    w.relight_dirty();
    let planted = w.build_chunk_mesh(0, 0, 1.).unwrap();
    assert_eq!(mesh.transparent.positions, planted.transparent.positions);
    assert_eq!(planted.cutout.positions.len(), 6 * 8);
    assert_eq!(w.get_light(8, y - 3, 8), w.get_light(7, y - 3, 8));
    assert_eq!(fluid_corner_heights(&w, 8, y - 2, 8, block::WATER), [1.; 4]);
    let mut sim = WaterSim::new();
    sim.on_block_change(&mut w, 8, y - 1, 8, 0);
    sim.process(&mut w, 1000, false);
    assert_eq!(w.get_block(8, y - 1, 8), block::KELP);
    let mut p = PlayerState::new([8.5, y as f32 - 4., 8.5]);
    p.step_physics(&w, MoveInput::default(), 0.1);
    assert!(p.feet_in_water && p.eye_in_water && p.air < p.air_max);
    w.set_block(8, y - 6, 8, block::AIR, 0);
    assert_eq!(w.take_detached().len(), 6);
    for h in y - 5..=y {
        assert_eq!(w.get_block(8, h, 8), block::WATER);
    }
}

#[test]
fn surface_dive_hold_breath_and_resurface() {
    let w = pool();
    let mut p = PlayerState::new([8.5, w.terrain.config.sea_level as f32 - 0.54, 8.5]);
    let step = |p: &mut PlayerState, jump, descend, n| {
        for _ in 0..n {
            p.step_physics(
                &w,
                MoveInput {
                    jump,
                    descend,
                    ..Default::default()
                },
                0.05,
            );
        }
    };
    step(&mut p, false, false, 20);
    assert_eq!(p.swim_mode(), Some(SwimMode::Surface));
    assert_eq!(p.air, p.air_max);
    step(&mut p, false, true, 20);
    assert_eq!(p.swim_mode(), Some(SwimMode::Dive));
    assert!(p.air < p.air_max);
    let depth = p.y;
    step(&mut p, false, false, 40);
    assert!((p.y - depth).abs() < 0.4);
    p.air = 0.1;
    step(&mut p, false, false, 25);
    assert!(p.hp < p.max_hp);
    step(&mut p, true, false, 50);
    assert_eq!(p.swim_mode(), Some(SwimMode::Surface));
    step(&mut p, false, false, 80);
    assert_eq!(p.air, p.air_max);
}

#[test]
fn marine_animals_spawn_in_suitable_water_and_respect_the_setting() {
    let mut world = home();
    let mut found = std::collections::HashSet::new();
    for (x, z) in [(-300, -724), (6536, -2680)] {
        let ((cx, cz), _, _) = World::chunk_of(x, z);
        for i in cx - 1..=cx + 1 {
            for j in cz - 1..=cz + 1 {
                world.ensure_chunk(i, j);
            }
        }
        for seed in 1..=12 {
            let mut mobs = MobManager::new(seed);
            mobs.spawn_passive = false;
            mobs.initial_spawn(&world, x as f32, z as f32);
            let mut p = PlayerState::new([x as f32, 106., z as f32]);
            for _ in 0..16 {
                mobs.update(&world, &mut p, false, 0.1);
            }
            assert!(mobs.mobs.is_empty());
            mobs.spawn_passive = true;
            for _ in 0..16 {
                mobs.update(&world, &mut p, false, 0.1);
            }
            assert!(mobs.mobs.iter().any(|m| m.kind.is_aquatic()));
            for m in &mobs.mobs {
                if !m.kind.is_aquatic() {
                    continue;
                }
                let col = world
                    .terrain
                    .column_at(m.x.floor() as i32, m.z.floor() as i32);
                assert_eq!(col.water_body(), Some(WaterBody::Marine));
                if m.kind == MobKind::Whale {
                    assert!(col.under_water_depth >= 14);
                }
                found.insert(m.kind);
            }
        }
    }
    for kind in [
        MobKind::Squid,
        MobKind::Dolphin,
        MobKind::SeaTurtle,
        MobKind::Whale,
    ] {
        assert!(found.contains(&kind), "missing {kind:?}");
    }
}

#[test]
fn ocean_life_roll_uses_the_habitable_zone_and_body_seed() {
    // Body seeds on either side of the 30% and 0.0004% thresholds.
    let mut config = create_planet(PlanetType::Ocean, Richness::Normal, None);
    for (in_zone, seed, expected) in [
        (true, 1_498_651, true),
        (true, 776_996, false),
        (false, 944_701, true),
        (false, 1_201_641, false),
    ] {
        config.allow_life = in_zone;
        assert_eq!(
            PlanetTerrain::new(seed, config, None).has_aquatic_life,
            expected
        );
    }

    for (seed, expected) in [(12345, false), (42, true)] {
        let g = Galaxy::new(seed);
        let b = g.home_system().find_body("p3").unwrap();
        assert!(b.in_habitable_zone);
        let t = PlanetTerrain::new(b.seed, b.config, Some(b.size_blocks));
        assert_eq!(t.has_aquatic_life, expected);
    }
}

#[test]
fn ocean_life_controls_reefs_and_wild_spawns_together() {
    // Compare identical shallow water with and without a native ecosystem.
    let mut config = create_planet(PlanetType::Ocean, Richness::Normal, None);
    for living in [false, true] {
        config.allow_life = living;
        let mut world = World::new(PlanetTerrain::new(12345, config, Some(153_600)));
        for cx in 2..=4 {
            world.ensure_chunk(cx, 0);
            let data = &world.chunks[&(cx, 0)].data;
            if !living {
                assert!(!data.iter().any(|&id| waterlogged(id)));
            } else if cx == 3 {
                for id in [
                    block::KELP,
                    block::WATER_GRASS,
                    block::CORAL,
                    block::FAN_CORAL,
                ] {
                    assert!(data.contains(&id));
                }
            }
        }
        let sea = config.sea_level;
        assert_eq!(world.get_block(56, sea, 8), block::WATER);
        let mut mobs = MobManager::new(33);
        mobs.initial_spawn(&world, 56., 8.);
        assert_eq!(mobs.mobs.iter().any(|m| m.kind.is_aquatic()), living);
        mobs.mobs.clear();
        let mut p = PlayerState::new([56., sea as f32, 8.]);
        for _ in 0..16 {
            mobs.update(&world, &mut p, false, 0.1);
        }
        assert_eq!(mobs.mobs.iter().any(|m| m.kind.is_aquatic()), living);
        if !living {
            assert!(mobs.release_fish(&world, FishSpecies::Tang, (56, sea, 8)));
        }
    }
}

#[test]
fn ocean_planets_have_sandy_basins_and_no_land_animals() {
    let mut config = create_planet(PlanetType::Ocean, Richness::Normal, None);
    config.allow_life = true;
    let mut world = World::new(PlanetTerrain::new(12345, config, Some(153600)));
    let mut beds = 0;
    for i in -1..=1 {
        for j in -1..=1 {
            world.ensure_chunk(i, j);
            for z in j * 16..j * 16 + 16 {
                for x in i * 16..i * 16 + 16 {
                    let col = world.terrain.column_at(x, z);
                    if col.water_body() == Some(WaterBody::Marine) {
                        beds += 1;
                        assert!(matches!(
                            world.get_block(x, col.height, z),
                            block::SAND | block::GRAVEL
                        ));
                    }
                }
            }
        }
    }
    assert!(beds > 100);
    let mut mobs = MobManager::new(33);
    mobs.initial_spawn(&world, 0., 0.);
    assert!(!mobs.mobs.is_empty() && mobs.mobs.iter().all(|m| m.kind.is_aquatic()));
}

#[test]
fn saved_edits_take_precedence_over_new_growth_and_items_round_trip() {
    use voxorb_core::voyage::{SurfaceSave, TravelerSave};
    let mut w = home();
    let mut p = PlayerState::new([-300., 102., -724.]);
    let (cx, cz) = (-19, -46);
    w.ensure_chunk(cx, cz);
    let i = w.chunks[&(cx, cz)]
        .data
        .iter()
        .position(|&id| id == block::KELP)
        .unwrap();
    let (x, y, z) = (
        cx * 16 + (i % 16) as i32,
        (i / 256) as i32,
        cz * 16 + (i % 256 / 16) as i32,
    );
    // Simulate an old edit below a previously undecorated water column.
    w.set_block(x, y - 1, z, block::AIR, 0);
    w.edits
        .get_mut(&(cx, cz))
        .unwrap()
        .retain(|&(_, h, _), _| i32::from(h) == y - 1);
    let save = SurfaceSave::capture(&w, &[], &p, 0.);
    let mut restored = home();
    save.restore_world(&mut restored);
    restored.ensure_chunk(cx, cz);
    assert_eq!(restored.get_block(x, y - 1, z), block::AIR);
    assert_eq!(restored.get_block(x, y, z), block::WATER);
    let items = [
        item::TURTLE_EGG,
        item::FISH,
        block::WATER_HYACINTH as u16,
        block::KELP as u16,
        block::LOTUS_ROOT as u16,
        block::LOTUS_LEAF as u16,
        block::LOTUS_FLOWER as u16,
    ];
    for id in items {
        p.inventory.add(id, 2, None);
    }
    let traveler = TravelerSave::capture(&p, &Default::default(), std::iter::empty());
    let json = serde_json::to_string(&traveler).unwrap();
    let mut loaded = PlayerState::new(p.spawn);
    serde_json::from_str::<TravelerSave>(&json)
        .unwrap()
        .restore(&mut loaded);
    for id in items {
        assert_eq!(loaded.inventory.count_of(id), 2);
    }
}

#[test]
fn harvesting_a_source_releases_its_plant_and_floating_rosette() {
    use voxorb_core::player::{raycast_block, raycast_source};
    let mut w = pool();
    let y = w.terrain.config.sea_level;
    w.set_block(8, y - 1, 8, block::CLAY, 0);
    let mut p = PlayerState::new([8.5, y as f32 + 1., 8.5]);
    let eye = p.eye_pos();
    let down = [0., -1., 0.];
    let floor = raycast_block(&w, eye, down, 5.).unwrap();
    p.inventory.add(block::WATER_GRASS as u16, 1, None);
    assert!(p.interact_or_place(&mut w, floor, false));
    assert_eq!(
        raycast_block(&w, eye, down, 5.).unwrap().block_id,
        block::WATER_GRASS
    );
    let mut source = raycast_source(&w, eye, down, 5.).unwrap();
    assert_eq!(source.block_id, block::WATER);
    p.inventory.add(block::WATER_HYACINTH as u16, 1, None);
    assert!(p.interact_or_place(&mut w, source, false));
    p.inventory.add(item::IRON_BUCKET, 1, None);
    source.ny = 0;
    assert!(p.interact_or_place(&mut w, source, false));
    assert_eq!(p.inventory.count_of(item::IRON_BUCKET_WATER), 1);
    assert_eq!(w.get_block(8, y + 1, 8), block::AIR);
    assert_eq!(
        w.take_detached().iter().map(|a| a.1).collect::<Vec<_>>(),
        [block::WATER_GRASS, block::WATER_HYACINTH]
    );
}

#[test]
fn lotus_planting_and_cutting_preserve_the_source() {
    use voxorb_core::player::{raycast_block, raycast_source};
    let mut w = pool();
    let y = w.terrain.config.sea_level;
    w.set_block(8, y - 1, 8, block::MUD, 0);
    let mut p = PlayerState::new([8.5, y as f32 + 1., 8.5]);
    let eye = p.eye_pos();
    let down = [0., -1., 0.];
    for pad in [block::LOTUS_LEAF, block::LOTUS_FLOWER] {
        let floor = raycast_block(&w, eye, down, 5.).unwrap();
        let source = raycast_source(&w, eye, down, 5.).unwrap();
        p.inventory.add(pad as u16, 1, None);
        assert!(!p.interact_or_place(&mut w, source, false));
        p.inventory.add(block::LOTUS_ROOT as u16, 1, None);
        p.selected_slot = 1;
        assert!(p.interact_or_place(&mut w, floor, false));
        p.selected_slot = 0;
        assert!(p.interact_or_place(&mut w, source, false));
        assert_eq!(w.get_block(8, y + 1, 8), pad);
        assert_eq!(raycast_source(&w, eye, down, 5.).unwrap().by, y);
        w.set_block(8, y, 8, block::WATER, 0);
        assert_eq!(w.take_detached(), [((8, y + 1, 8), pad, 0)]);
        assert_eq!(w.get_block(8, y + 1, 8), block::AIR);
    }
}

#[test]
fn frogs_and_tadpoles_spawn_in_loaded_swamp_pools() {
    let mut w = home();
    for (x, z) in [(608, 672), (-1248, 23344)] {
        for i in x / 16 - 1..=x / 16 + 1 {
            for j in z / 16 - 1..=z / 16 + 1 {
                w.ensure_chunk(i, j);
            }
        }
        let mut mobs = MobManager::new(814);
        mobs.spawn_passive = false;
        mobs.initial_spawn(&w, x as f32, z as f32);
        assert!(mobs.mobs.is_empty());
        mobs.spawn_passive = true;
        mobs.initial_spawn(&w, x as f32, z as f32);
        for kind in [MobKind::Tadpole, MobKind::Frog] {
            let mut seen = false;
            for m in mobs.mobs.iter().filter(|m| m.kind == kind) {
                let (i, j, k) = (m.x.floor() as i32, m.y.floor() as i32, m.z.floor() as i32);
                assert!(w.terrain.column_at(i, k).is_swamp_pool());
                assert!(is_water(w.get_block(i, j, k)));
                seen = true;
            }
            assert!(seen, "missing {kind:?} at {x} {z}");
        }
    }
}

fn one_block_pond() -> World {
    let mut w = home();
    let mut data = vec![block::AIR; CHUNK_VOLUME];
    for i in 0..256 {
        data[119 * 256 + i] = block::MUD;
        data[120 * 256 + i] = block::MUD;
    }
    data[Chunk::idx(8, 120, 8)] = block::WATER;
    w.insert_generated_chunk((0, 0), data);
    w
}

#[test]
fn tadpole_grows_in_water_then_hops_onto_the_bank() {
    let mut w = one_block_pond();
    let mut p = PlayerState::new([8., 121., 8.]);
    let mut mobs = MobManager::new(31);
    mobs.spawn_passive = false;
    let id = mobs.spawn_mob(MobKind::Tadpole, 8.5, 120.45, 8.5);
    w.set_block(8, 120, 8, block::AIR, 0);
    for _ in 0..50 {
        mobs.update(&w, &mut p, false, 0.1);
    }
    w.set_block(8, 120, 8, block::LOTUS_ROOT, 0);
    for _ in 0..(TADPOLE_GROWTH_SECONDS * 10.) as usize - 1 {
        assert!(mobs.update(&w, &mut p, false, 0.1).is_empty());
        let m = &mobs.mobs[0];
        assert_eq!(m.kind, MobKind::Tadpole);
        assert!((8.18..=8.82).contains(&m.x) && (8.18..=8.82).contains(&m.z));
        assert!((120.0..120.74).contains(&m.y));
    }
    let mut landed = false;
    for _ in 0..70 {
        mobs.update(&w, &mut p, false, 0.05);
        assert_eq!(mobs.mobs.len(), 1);
        let m = &mobs.mobs[0];
        if m.on_ground && m.y >= 121. {
            assert_eq!(m.id, id);
            assert_eq!(m.kind, MobKind::Frog);
            assert_eq!(m.hp, mob_spec(MobKind::Frog).hp);
            landed = true;
            break;
        }
    }
    assert!(landed);
}

#[test]
fn natural_fish_can_spawn_in_a_single_layer_of_river_or_sea_water() {
    let mut w = home();
    for (x, body) in [(-136, WaterBody::Fresh), (-340, WaterBody::Marine)] {
        let z = -1000;
        let col = w.terrain.column_at(x, z);
        assert_eq!(col.water_body(), Some(body));
        assert_eq!(col.under_water_depth, 1);
        let ((cx, cz), _, _) = World::chunk_of(x, z);
        // Only load the one-deep cells near the player.
        for cx in cx - 1..=cx + 1 {
            for cz in cz - 1..=cz + 1 {
                let mut data = vec![block::AIR; CHUNK_VOLUME];
                for i in 0..16 {
                    for k in 0..16 {
                        let c = w.terrain.column_at(cx * 16 + i, cz * 16 + k);
                        if c.under_water_depth == 1 && c.water_body() == Some(body) {
                            data[Chunk::idx(i as usize, (c.height + 1) as usize, k as usize)] =
                                block::WATER;
                        }
                    }
                }
                w.insert_generated_chunk((cx, cz), data);
            }
        }
        let mut mobs = MobManager::new(714);
        // A narrow shoreline can be missed by a single random spawn pass.
        for _ in 0..16 {
            mobs.initial_spawn(&w, x as f32, z as f32);
            if !mobs.mobs.is_empty() {
                break;
            }
        }
        assert!(!mobs.mobs.is_empty(), "missing fish at {x}");
        assert!(mobs
            .mobs
            .iter()
            .all(|m| matches!(m.kind, MobKind::Fish(species)
            if FishSpecies::native(body, col.climate).contains(&species))));
    }
}

#[test]
fn every_fish_can_be_kept_and_recaptured_in_one_source_block() {
    let w = one_block_pond();
    for fish in FishSpecies::ALL {
        let mut mobs = MobManager::new(62);
        mobs.spawn_passive = false;
        assert_eq!(FishSpecies::from_bucket(fish.bucket()), Some(fish));
        assert!(!mobs.release_fish(&w, fish, (7, 120, 8)));
        assert!(mobs.release_fish(&w, fish, (8, 120, 8)));
        assert!(!mobs.release_fish(&w, fish, (8, 120, 8)));
        let mut p = PlayerState::new([8., 121., 8.]);
        let old_yaw = mobs.mobs[0].yaw;
        for _ in 0..300 {
            mobs.update(&w, &mut p, false, 0.05);
            let m = &mobs.mobs[0];
            let spec = mob_spec(m.kind);
            let r = spec.width * 0.5;
            assert!((8. + r..=9. - r).contains(&m.x) && (8. + r..=9. - r).contains(&m.z));
            assert!(m.y >= 120. && m.y + spec.height <= 120.889);
        }
        assert_ne!(mobs.mobs[0].yaw, old_yaw);
        p.x = 200.;
        mobs.update(&w, &mut p, false, 0.05);
        let saved = serde_json::to_string(&mobs.kept_fish()).unwrap();
        let mut loaded = MobManager::new(1);
        loaded.restore_fish(&serde_json::from_str::<Vec<_>>(&saved).unwrap());
        let m = &loaded.mobs[0];
        let eye = [m.x, 122., m.z];
        assert_eq!(loaded.catch_fish(&w, eye, [0., -1., 0.]), Some(fish));
        assert!(loaded.kept_fish().is_empty());
    }
}
