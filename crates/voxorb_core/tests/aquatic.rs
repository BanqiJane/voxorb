use voxorb_core::{
    block_ids::{block, is_water, item, waterlogged},
    galaxy::Galaxy,
    mobs::{FishSpecies, MobKind, MobManager},
    planets::{ClimateZone, PlanetTerrain, WaterBody},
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
                    assert_eq!(b, block::KELP);
                    assert_eq!(world.get_block(x, y - 1, z), block::KELP);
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
fn ocean_planets_have_sandy_basins_and_no_land_animals() {
    use voxorb_core::planets::{create_planet, PlanetTerrain, PlanetType, Richness};
    let mut world = World::new(PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Ocean, Richness::Normal, None),
        Some(153600),
    ));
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
