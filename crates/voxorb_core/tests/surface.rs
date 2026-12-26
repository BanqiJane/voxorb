use voxorb_core::{
    block_ids::block,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    shapes::BlockAccess,
    world::World,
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
