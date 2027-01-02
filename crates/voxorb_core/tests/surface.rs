use voxorb_core::{
    block_ids::block,
    blocks::ItemStack,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    player::{MoveInput, PlayerState, RayHit},
    shapes::{snow_layer_count, BlockAccess},
    terrain_common::{CHUNK_VOLUME, HEIGHT},
    voyage::SurfaceSave,
    world::{Chunk, World},
};

#[test]
fn generated_chunks_apply_pending_edits_once_and_expose_evicted_edges() {
    let mut world = World::new(PlanetTerrain::new(
        13,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        Some(1024),
    ));
    world.ensure_chunk(0, 0);
    let key = (1, 0);
    let terrain = world.terrain.generate_chunk(key.0, key.1);
    world.set_block(16, 219, 3, block::STONE, 0);
    world.set_block(16, 220, 3, block::TORCH, 0);
    assert!(world.insert_generated_chunk(key, terrain.clone()));
    assert_eq!(world.get_block(16, 220, 3), block::TORCH);
    assert_eq!(world.get_light(15, 220, 3).1, 14);
    world.set_block(16, 220, 3, block::STONE, 0);
    assert!(!world.insert_generated_chunk(key, terrain));
    assert_eq!(world.get_block(16, 220, 3), block::STONE);
    world.chunks.get_mut(&(0, 0)).unwrap().mesh_dirty = false;
    assert_eq!(world.evict_far_chunks(0, 0, 0), [key]);
    assert!(world.chunks[&(0, 0)].mesh_dirty);
    assert_eq!(world.map_columns[&key][3 * 16] as u8, block::STONE);
}

#[test]
fn mirrored_chunks_use_one_copy_for_collision_lighting_mesh_and_saved_edits() {
    let mut world = World::new(PlanetTerrain::new(
        33,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        Some(1024),
    ));
    assert!(world.ensure_chunk(0, 32));
    assert!(!world.ensure_chunk(-32, 31));
    assert!(world.ensure_chunk(0, 31));
    assert_eq!(world.chunk_image((-32, 31), (0, 31)), (0, 32));
    world.set_block(1, 230, 512, block::CHEST, 0);
    assert_eq!(world.get_block(-511, 230, 511), block::CHEST);
    assert_eq!(world.get_meta(-511, 230, 511), 2);
    assert_eq!(world.get_meta(1, 230, 512), 0);
    world.set_block(2, 230, 512, block::TORCH, 0);
    world.relight_dirty();
    assert_eq!(world.get_light(2, 230, 511).1, 14);
    let mesh = world.build_chunk_mesh(0, 32, 1.0).unwrap();
    assert!(mesh
        .opaque
        .positions
        .iter()
        .any(|p| p[1] > 230.0 && p[2] > 512.0));
    assert!(world.evict_far_chunks(0, 31, 1).is_empty());
    assert_eq!(world.evict_far_chunks(0, 0, 1).len(), 2);
    world.ensure_chunk(0, 32);
    assert_eq!(world.get_block(1, 230, 512), block::CHEST);
    assert_eq!(world.get_meta(1, 230, 512), 0);
    world.ensure_chunk(32, 0);
    world.set_block(512, 215, 5, block::COPPER_BLOCK, 0);
    assert_eq!(world.get_block(-512, 215, 5), block::COPPER_BLOCK);
    assert_eq!(world.chunks.len(), 2);
}

#[test]
fn growth_respects_obstacles_soil_and_persistent_leaves() {
    let mut w = World::new(PlanetTerrain::new(
        7,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        None,
    ));
    w.ensure_chunk(0, 0);
    w.set_block(7, 205, 7, block::DIRT, 0);
    w.set_block(7, 206, 7, block::BIRCH_SAPLING, 0);
    w.set_block(7, 207, 7, block::STONE, 0);
    assert!(!w.grow_sapling((7, 206, 7), 101));
    assert_eq!(w.get_block(7, 206, 7), block::BIRCH_SAPLING);
    w.set_block(7, 207, 7, block::AIR, 0);
    assert!(w.grow_sapling((7, 206, 7), 101));
    assert_eq!(w.get_block(7, 206, 7), block::BIRCH_LOG);
    w.set_block(6, 206, 7, block::BIRCH_LEAVES, 0);
    w.tick_plant((6, 206, 7), 1);
    assert_eq!(w.get_block(6, 206, 7), block::BIRCH_LEAVES);
    w.set_block(6, 229, 7, block::LEAVES, 0);
    w.persistent_leaves.insert((6, 229, 7));
    w.tick_plant((6, 229, 7), 1);
    assert_eq!(w.get_block(6, 229, 7), block::LEAVES);
    w.persistent_leaves.clear();
    w.tick_plant((6, 229, 7), 1);
    assert_eq!(w.get_block(6, 229, 7), block::AIR);
    w.set_block(8, 206, 8, block::CROP1, 0);
    w.tick_plant((8, 206, 8), 1);
    w.tick_plant((8, 206, 8), 2);
    assert_eq!(w.get_block(8, 206, 8), block::CROP3);
}

fn grass_world(data: Vec<u8>) -> World {
    let mut w = World::new(PlanetTerrain::new(
        7,
        create_planet(PlanetType::Life, Richness::Normal, None),
        None,
    ));
    w.insert_generated_chunk((0, 0), data);
    w
}

fn top_hit(id: u8, y: i32) -> RayHit {
    RayHit {
        bx: 6,
        by: y,
        bz: 4,
        nx: 0,
        ny: 1,
        nz: 0,
        block_id: id,
    }
}

#[test]
fn snowfall_stops_at_one_block_and_only_uses_exposed_full_cubes() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let p = PlayerState::new([3.5, 10., 3.5]);
    w.set_block(6, 5, 4, block::DIRT, 0);
    w.set_block(6, 10, 4, block::GLASS, 0);
    for n in 1..=7 {
        assert!(w.accumulate_snow(6, 4, &p));
        assert_eq!(w.get_block(6, 11, 4), block::SNOW_LAYER);
        assert_eq!(snow_layer_count(w.get_meta(6, 11, 4)), n);
        assert_eq!(w.get_block(6, 6, 4), block::AIR);
    }
    assert!(w.accumulate_snow(6, 4, &p));
    assert_eq!(w.get_block(6, 11, 4), block::SNOW);
    assert_eq!(w.get_meta(6, 11, 4), 0);
    assert!(!w.accumulate_snow(6, 4, &p));
    assert_eq!(w.get_block(6, 12, 4), block::AIR);

    for id in [
        block::SNOW,
        block::ICE,
        block::WATER,
        block::LAVA,
        block::KELP,
        block::OAK_SLAB,
        block::TALL_GRASS,
        block::TORCH,
        block::CACTUS,
        block::CHEST,
    ] {
        w.set_block(5, 9, 4, block::STONE, 0);
        w.set_block(5, 10, 4, id, 0);
        assert!(!w.accumulate_snow(5, 4, &p), "support {id}");
        assert_eq!(w.get_block(5, 10, 4), id);
        assert_eq!(w.get_block(5, 11, 4), block::AIR);
    }
    w.set_block(5, HEIGHT - 1, 4, block::STONE, 0);
    assert!(!w.accumulate_snow(5, 4, &p));
    w.set_block(7, 10, 4, block::ICE, 0);
    w.set_block(7, 11, 4, block::SNOW_LAYER, 2);
    assert!(!w.accumulate_snow(7, 4, &p));
    assert_eq!(w.get_meta(7, 11, 4), 2);
    w.set_block(8, 10, 4, block::STONE, 0);
    w.evict_far_chunks(2, 2, 0);
    assert!(!w.accumulate_snow(8, 4, &p));
}

#[test]
fn placing_and_accumulating_snow_never_trap_the_player_or_spend_a_rejected_layer() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let mut p = PlayerState::new([6.5, 11., 4.5]);
    p.inventory.slots[0] = Some(ItemStack::new(block::SNOW_LAYER as u16, 8, None));
    w.set_block(6, 10, 4, block::STONE, 0);
    let floor = top_hit(block::STONE, 10);
    let snow = top_hit(block::SNOW_LAYER, 11);
    assert!(!p.interact_or_place(&mut w, floor, false));
    assert!(!w.accumulate_snow(6, 4, &p));
    p.x = 5.5;
    assert!(p.interact_or_place(&mut w, floor, false));
    for meta in 0..7 {
        p.x = 5.9; // Only the edge of the player's footprint overlaps.
        p.y = 11. + meta as f32 / 8.;
        assert!(!p.interact_or_place(&mut w, snow, false));
        assert!(!w.accumulate_snow(6, 4, &p));
        assert_eq!(w.get_meta(6, 11, 4), meta);
        assert_eq!(
            p.inventory.count_of(block::SNOW_LAYER as u16),
            7 - meta as u32
        );
        p.on_ground = true;
        p.step_physics(
            &w,
            MoveInput {
                jump: true,
                ..Default::default()
            },
            0.05,
        );
        assert!(p.vy > 0.);
        p.x = 5.5;
        assert!(p.interact_or_place(&mut w, snow, false));
    }
    assert_eq!(w.get_block(6, 11, 4), block::SNOW);
    assert!(p.inventory.slots[0].is_none());
}

#[test]
fn torches_need_a_full_support_on_placement_replacement_and_reload() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let mut p = PlayerState::new([3.5, 10., 3.5]);
    p.inventory.slots[0] = Some(ItemStack::new(block::TORCH as u16, 4, None));
    w.set_block(6, 9, 4, block::STONE, 0);
    for id in [
        block::SNOW_LAYER,
        block::OAK_SLAB,
        block::OAK_STAIRS,
        block::OAK_FENCE,
        block::OAK_FENCE_GATE,
        block::OAK_TRAPDOOR,
        block::IRON_DOOR,
        block::CACTUS,
        block::CHEST,
    ] {
        w.set_block(6, 10, 4, id, 0);
        assert!(
            !p.interact_or_place(&mut w, top_hit(id, 10), true),
            "support {id}"
        );
        assert_eq!(w.get_block(6, 11, 4), block::AIR);
    }
    assert_eq!(p.inventory.count_of(block::TORCH as u16), 4);
    for id in [block::SNOW, block::GLASS, block::LOG, block::STONE] {
        w.set_block(6, 10, 4, id, 0);
        assert!(p.interact_or_place(&mut w, top_hit(id, 10), false));
        w.set_block(6, 10, 4, block::SNOW_LAYER, 6);
        assert_eq!(w.get_block(6, 11, 4), block::AIR);
        assert_eq!(w.take_detached(), [((6, 11, 4), block::TORCH, 0)]);
    }
    // Simulate an old save with a torch on seven layers and one on a full block.
    w.set_block(6, 11, 4, block::TORCH, 0);
    w.set_block(7, 10, 4, block::STONE, 0);
    w.set_block(7, 11, 4, block::TORCH, 0);
    let saved = SurfaceSave::capture(&w, &[], &p, 0.);
    let mut loaded = World::new(w.terrain.clone());
    saved.restore_world(&mut loaded);
    loaded.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    assert_eq!(loaded.take_detached(), [((6, 11, 4), block::TORCH, 0)]);
    assert_eq!(loaded.get_block(6, 11, 4), block::AIR);
    assert_eq!(loaded.get_block(7, 11, 4), block::TORCH);
    loaded.evict_far_chunks(2, 2, 0);
    loaded.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    assert!(loaded.take_detached().is_empty());
}

#[test]
fn torches_keep_flush_supports_and_drop_when_the_panel_opens() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let mut p = PlayerState::new([3.5, 10., 3.5]);
    p.inventory.slots[0] = Some(ItemStack::new(block::TORCH as u16, 5, None));
    for (id, meta) in [
        (block::OAK_SLAB, 8),
        (block::BARREL, 0),
        (block::IRON_BARS, 0),
        (block::OAK_TRAPDOOR, 8),
        (block::IRON_TRAPDOOR, 9),
    ] {
        w.set_block(6, 10, 4, id, meta);
        let hit = top_hit(id, 10);
        assert!(p.interact_or_place(&mut w, hit, true));
        assert_eq!(w.get_block(6, 11, 4), block::TORCH);
        match id {
            block::OAK_SLAB => w.set_block(6, 10, 4, id, 0),
            block::OAK_TRAPDOOR | block::IRON_TRAPDOOR => {
                assert!(p.interact_or_place(&mut w, hit, false));
            }
            _ => w.set_block(6, 10, 4, block::AIR, 0),
        }
        assert_eq!(w.get_block(6, 11, 4), block::AIR);
        assert_eq!(w.take_detached(), [((6, 11, 4), block::TORCH, 0)]);
    }
}

#[test]
fn wall_torches_follow_the_clicked_face_even_when_there_is_a_floor() {
    use voxorb_core::{player::raycast_block, shapes::FACING_DIRS};
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let mut p = PlayerState::new([3.5, 10., 3.5]);
    p.inventory.slots[0] = Some(ItemStack::new(block::TORCH.into(), 4, None));
    for (dx, dz) in FACING_DIRS {
        let (x, z) = (6 + dx, 4 + dz);
        w.set_block(6, 10, 4, block::STONE, 0);
        w.set_block(x, 9, z, block::STONE, 0);
        let hit = RayHit {
            nx: dx,
            ny: 0,
            nz: dz,
            ..top_hit(block::STONE, 10)
        };
        assert!(p.interact_or_place(&mut w, hit, false));
        let meta = w.get_meta(x, 10, z);
        assert_ne!(meta, 0);
        w.set_block(x, 9, z, block::AIR, 0);
        w.set_block(6, 10, 4, block::GLASS, 0);
        assert_eq!(w.get_block(x, 10, z), block::TORCH);
        assert!(w.take_detached().is_empty());
        w.relight_dirty();
        assert_eq!(w.get_light(x, 10, z).1, 15);
        let mesh = w.build_chunk_mesh(0, 0, 0.).unwrap();
        let &[a, b, c, d] = mesh.cutout.positions.first_chunk().unwrap();
        let offset = |v: [f32; 3]| (v[0] - 6.5) * dx as f32 + (v[2] - 4.5) * dz as f32;
        assert!((offset(a).min(offset(b)) - 0.5).abs() < 0.001);
        assert!(offset(c) > offset(a) && offset(d) > offset(b));
        let &[base, _, tip, _] = mesh.cutout.positions.last_chunk().unwrap();
        assert!(tip[1] > base[1] && offset(tip) == offset(base));
        let aim = |y| {
            let eye = [6.5 + 2. * dx as f32, y, 4.5 + 2. * dz as f32];
            raycast_block(&w, eye, [-dx as f32, 0., -dz as f32], 4.)
                .unwrap()
                .block_id
        };
        assert_eq!(aim(10.5), block::TORCH);
        assert_eq!(aim(10.1), block::GLASS);
        w.set_block(x, 9, z, block::STONE, 0);
        w.set_block(6, 10, 4, block::OAK_SLAB, 0);
        assert_eq!(w.get_block(x, 10, z), block::AIR);
        assert_eq!(w.take_detached(), [((x, 10, z), block::TORCH, meta)]);
        w.relight_dirty();
        assert_eq!(w.get_light(x, 10, z).1, 0);
    }
    assert!(p.inventory.slots[0].is_none());
}

#[test]
fn torches_reject_partial_walls_and_undersides_without_using_the_stack() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let mut p = PlayerState::new([3.5, 10., 3.5]);
    p.inventory.slots[0] = Some(ItemStack::new(block::TORCH.into(), 1, None));
    w.set_block(7, 9, 4, block::STONE, 0);
    for id in [
        block::OAK_SLAB,
        block::SNOW_LAYER,
        block::CACTUS,
        block::IRON_BARS,
        block::WATER,
    ] {
        w.set_block(6, 10, 4, id, 0);
        let hit = RayHit {
            nx: 1,
            ny: 0,
            ..top_hit(id, 10)
        };
        assert!(!p.interact_or_place(&mut w, hit, true));
    }
    w.set_block(6, 10, 4, block::STONE, 0);
    w.set_block(6, 8, 4, block::STONE, 0);
    let hit = RayHit {
        ny: -1,
        ..top_hit(block::STONE, 10)
    };
    assert!(!p.interact_or_place(&mut w, hit, false));
    assert_eq!(p.inventory.count_of(block::TORCH.into()), 1);
}

#[test]
fn wall_torches_wait_for_their_support_across_a_polar_chunk_boundary() {
    let terrain = PlanetTerrain::new(
        7,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        Some(1024),
    );
    let mut w = World::new(terrain.clone());
    let wall = w.chunk_key(0, 31);
    let torch = w.chunk_key(0, 32);
    let empty = || vec![block::AIR; CHUNK_VOLUME];
    w.insert_generated_chunk(wall, empty());
    w.insert_generated_chunk(torch, empty());
    let mut p = PlayerState::new([3.5, 10., 510.5]);
    p.inventory.slots[0] = Some(ItemStack::new(block::TORCH.into(), 1, None));
    w.set_block(6, 10, 511, block::STONE, 0);
    let hit = RayHit {
        bz: 511,
        ny: 0,
        nz: 1,
        ..top_hit(block::STONE, 10)
    };
    assert!(p.interact_or_place(&mut w, hit, false));
    let meta = w.get_meta(6, 10, 512);
    assert_ne!(meta, w.get_meta(-506, 10, 511));
    let save = SurfaceSave::capture(&w, &[], &p, 0.);
    let mut loaded = World::new(terrain);
    save.restore_world(&mut loaded);
    loaded.insert_generated_chunk(torch, empty());
    assert!(loaded.take_detached().is_empty());
    loaded.insert_generated_chunk(wall, empty());
    assert_eq!(loaded.get_block(6, 10, 512), block::TORCH);
    assert_eq!(loaded.get_meta(6, 10, 512), meta);
    loaded.set_block(6, 10, 511, block::AIR, 0);
    assert_eq!(loaded.take_detached(), [((6, 10, 512), block::TORCH, meta)]);

    // Remove the wall while the torch is unloaded. On the next visit the
    // saved torch loads first and must drop exactly once when the wall loads.
    w.evict_far_chunks(0, 31, 0);
    w.set_block(6, 10, 511, block::AIR, 0);
    w.evict_far_chunks(0, 0, 0);
    w.insert_generated_chunk(torch, empty());
    assert!(w.take_detached().is_empty());
    w.insert_generated_chunk(wall, empty());
    assert_eq!(w.get_block(6, 10, 512), block::AIR);
    assert_eq!(w.take_detached().len(), 1);
}

#[test]
fn unsupported_placement_keeps_stack_and_water_preserves_detached_metadata() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    let mut player = PlayerState::new([3.5, 10., 3.5]);
    w.set_block(6, 10, 4, block::DIRT, 0);
    let side = RayHit {
        bx: 6,
        by: 10,
        bz: 4,
        nx: 1,
        ny: 0,
        nz: 0,
        block_id: block::DIRT,
    };
    for id in [
        block::TALL_GRASS,
        block::FLOWER_RED,
        block::SNOW_LAYER,
        block::SIGN,
    ] {
        player.inventory.slots[0] = Some(ItemStack::new(id as u16, 1, None));
        assert!(!player.interact_or_place(&mut w, side, false));
        assert_eq!(player.inventory.count_of(id as u16), 1);
        assert_eq!(w.get_block(7, 10, 4), block::AIR);
    }
    w.set_block(6, 11, 4, block::SNOW_LAYER, 4);
    w.set_block(6, 11, 4, block::WATER, 0);
    assert_eq!(w.take_detached(), [((6, 11, 4), block::SNOW_LAYER, 4)]);
    assert!(w.take_detached().is_empty());
}

#[test]
fn tossed_tool_stops_at_wall_and_can_be_picked_up_after_delay() {
    use voxorb_core::{
        block_ids::item, blocks::ItemStack, drops::DropManager, player::PlayerState,
    };
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    for z in 0..16 {
        w.set_block(8, 9, z, block::STONE, 0);
    }
    for y in 10..=12 {
        w.set_block(8, y, 7, block::STONE, 0);
    }
    let mut player = PlayerState::new([8.5, 10., 8.5]);
    let mut drops = DropManager::new();
    let tool = ItemStack::new(item::IRON_PICKAXE, 1, Some(32));
    drops.toss(&player, tool.clone());
    for _ in 0..60 {
        assert!(!drops.update(&mut w, &mut player, 1. / 60.));
        assert!(drops.drops[0].z >= 8.);
    }
    assert_eq!(player.inventory.count_of(tool.id), 0);
    let mut pickups = 0;
    for _ in 0..60 {
        pickups += u32::from(drops.update(&mut w, &mut player, 1. / 60.));
    }
    assert_eq!(pickups, 1);
    assert!(drops.drops.is_empty());
    assert_eq!(player.inventory.slots[0], Some(tool.clone()));
    player.z = 13.5;
    let tool = ItemStack::take_from(&mut player.inventory.slots[0], 1).unwrap();
    drops.toss(&player, tool);
    for _ in 0..120 {
        drops.update(&mut w, &mut player, 1. / 60.);
    }
    assert!(drops.drops[0].z < player.z - 1.6);
}

#[test]
fn grass_spreads_on_random_ticks_across_chunks_and_keeps_growing() {
    let mut data = vec![block::AIR; CHUNK_VOLUME];
    data[Chunk::idx(15, 15, 8)] = block::GRASS;
    let mut w = grass_world(data);
    w.insert_generated_chunk((1, 0), vec![block::AIR; CHUNK_VOLUME]);
    for chunk in w.chunks.values_mut() {
        chunk.mesh_revision = 1;
    }
    w.set_block(16, 16, 8, block::DIRT, 0);
    w.set_block(17, 16, 8, block::DIRT, 0);
    w.relight_dirty();

    // Only the newly grown grass in the second chunk can reach the last block.
    for tick in 0..20_000 {
        assert!(w.random_tick(tick, (0, 0)).is_empty());
        if w.get_block(17, 16, 8) == block::GRASS {
            break;
        }
    }
    assert_eq!(w.get_block(16, 16, 8), block::GRASS);
    assert_eq!(w.get_block(17, 16, 8), block::GRASS);
    w.evict_far_chunks(0, 0, 0);
    w.insert_generated_chunk((1, 0), vec![block::AIR; CHUNK_VOLUME]);
    assert_eq!(w.get_block(17, 16, 8), block::GRASS);
}

#[test]
fn savanna_grass_only_spreads_from_and_to_exposed_soil() {
    let mut w = grass_world(vec![block::AIR; CHUNK_VOLUME]);
    w.set_block(8, 10, 8, block::SAVANNA_GRASS, 0);
    w.set_block(8, 11, 8, block::STONE, 0);
    w.set_block(7, 9, 7, block::DIRT, 0);
    w.set_block(7, 10, 7, block::TALL_GRASS, 0);
    w.set_block(8, 10, 7, block::DIRT, 0);
    w.set_block(8, 11, 7, block::WATER, 0);
    w.set_block(9, 10, 8, block::DIRT, 0);
    w.set_block(9, 11, 8, block::STONE, 0);
    w.set_block(7, 10, 8, block::FARMLAND, 0);
    w.relight_dirty();
    w.tick_plant((8, 10, 8), 1);
    assert_eq!(w.get_block(7, 9, 7), block::DIRT);

    w.set_block(8, 11, 8, block::AIR, 0);
    w.relight_dirty();
    w.tick_plant((8, 10, 8), 2);
    assert_eq!(w.get_block(7, 9, 7), block::SAVANNA_GRASS);
    assert_eq!(w.get_block(7, 10, 7), block::TALL_GRASS);
    w.tick_plant((8, 10, 8), 3);
    assert_eq!(w.get_block(8, 10, 7), block::DIRT);
    assert_eq!(w.get_block(9, 10, 8), block::DIRT);
    assert_eq!(w.get_block(7, 10, 8), block::FARMLAND);
}

#[test]
fn grass_can_spread_in_a_torch_lit_tunnel_at_light_level_nine() {
    let mut data = vec![block::STONE; CHUNK_VOLUME];
    for x in 2..=8 {
        data[Chunk::idx(x, 11, 8)] = block::AIR;
    }
    data[Chunk::idx(1, 11, 8)] = block::TORCH;
    data[Chunk::idx(7, 10, 8)] = block::GRASS;
    data[Chunk::idx(8, 10, 8)] = block::DIRT;
    let mut w = grass_world(data);
    assert_eq!(w.get_light(7, 11, 8), (0, 9));
    assert_eq!(w.get_light(8, 11, 8), (0, 8));
    w.tick_plant((7, 10, 8), 1);
    assert_eq!(w.get_block(8, 10, 8), block::DIRT);

    w.set_block(2, 11, 8, block::TORCH, 0);
    w.relight_dirty();
    assert_eq!(w.get_light(8, 11, 8), (0, 9));
    w.tick_plant((7, 10, 8), 2);
    assert_eq!(w.get_block(8, 10, 8), block::GRASS);
}

#[test]
fn bucket_collects_sources_on_deep_water_and_reacts_with_lava() {
    use voxorb_core::block_ids::item;
    use voxorb_core::player::{raycast_source, PlayerState};
    let mut w = World::new(PlanetTerrain::new(
        7,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        None,
    ));
    w.ensure_chunk(0, 0);
    let mut player = PlayerState::new([8.5, 217.0, 8.5]);
    player.inventory.add(item::IRON_BUCKET, 1, None);
    w.set_block(8, 216, 8, block::WATER, 3);
    let ray = |w: &World| raycast_source(w, [8.5, 218.0, 8.5], [0.0, -1.0, 0.0], 5.0);
    assert!(ray(&w).is_none());
    w.set_block(8, 215, 8, block::WATER, 0);
    let mut hit = ray(&w).unwrap();
    assert_eq!(hit.by, 215);
    hit.ny = 0;
    assert!(player.interact_or_place(&mut w, hit, false));
    assert_eq!(player.inventory.count_of(item::IRON_BUCKET_WATER), 1);
    assert_eq!(w.get_block(8, 215, 8), block::AIR);
    w.set_block(8, 215, 8, block::LAVA, 0);
    assert!(player.interact_or_place(&mut w, hit, false));
    assert_eq!(w.get_block(8, 215, 8), block::OBSIDIAN);
    assert_eq!(player.inventory.count_of(item::IRON_BUCKET), 1);
}
