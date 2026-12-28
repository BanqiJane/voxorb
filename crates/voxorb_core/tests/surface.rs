use voxorb_core::{
    block_ids::block,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    shapes::BlockAccess,
    terrain_common::CHUNK_VOLUME,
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
    world.set_block(16, 220, 3, block::TORCH, 0);
    assert!(world.insert_generated_chunk(key, terrain.clone()));
    assert_eq!(world.get_block(16, 220, 3), block::TORCH);
    assert_eq!(world.get_light(15, 220, 3).1, 13);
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
    assert_eq!(world.get_light(2, 230, 511).1, 13);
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

#[test]
fn unsupported_placement_keeps_stack_and_water_preserves_detached_metadata() {
    use voxorb_core::{
        blocks::ItemStack,
        player::{PlayerState, RayHit},
    };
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
        block::TORCH,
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
        drops.update(&mut w, &mut player, 1. / 60.);
        assert!(drops.drops[0].z >= 8.);
    }
    assert_eq!(player.inventory.count_of(tool.id), 0);
    for _ in 0..60 {
        drops.update(&mut w, &mut player, 1. / 60.);
    }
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
    for x in 3..=8 {
        data[Chunk::idx(x, 11, 8)] = block::AIR;
    }
    data[Chunk::idx(2, 11, 8)] = block::TORCH;
    data[Chunk::idx(7, 10, 8)] = block::GRASS;
    data[Chunk::idx(8, 10, 8)] = block::DIRT;
    let mut w = grass_world(data);
    assert_eq!(w.get_light(7, 11, 8), (0, 9));
    assert_eq!(w.get_light(8, 11, 8), (0, 8));
    w.tick_plant((7, 10, 8), 1);
    assert_eq!(w.get_block(8, 10, 8), block::DIRT);

    w.set_block(3, 11, 8, block::TORCH, 0);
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
