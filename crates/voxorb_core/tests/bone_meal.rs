use voxorb_core::{
    block_ids::{block::*, is_flower_block, is_sapling_block, item},
    blocks::ItemStack,
    dyes::FLOWERS,
    growth::{BoneMealResult, TreeStage},
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    player::{GameMode, PlayerState, RayHit},
    shapes::BlockAccess,
    terrain_common::{CHUNK_VOLUME, HEIGHT},
    voyage::SurfaceSave,
    world::{BlockPos, World},
};

fn empty() -> World {
    World::new(PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        Some(1024),
    ))
}

fn garden() -> (World, PlayerState) {
    let mut world = empty();
    world.insert_generated_chunk((0, 0), vec![AIR; CHUNK_VOLUME]);
    let mut player = PlayerState::new([2., 10., 2.]);
    player.inventory.slots[0] = Some(ItemStack::new(item::BONE_MEAL, 64, None));
    (world, player)
}

fn hit(w: &World, (bx, by, bz): BlockPos) -> RayHit {
    RayHit {
        bx,
        by,
        bz,
        nx: 0,
        ny: 1,
        nz: 0,
        block_id: w.get_block_raw(bx, by, bz),
    }
}

fn apply(w: &mut World, p: &mut PlayerState, pos: BlockPos) -> bool {
    let h = hit(w, pos);
    p.interact_or_place(w, h, false)
}

#[test]
fn grass_scatter_is_four_by_four_across_chunk_edges_and_skips_occupied_cells() {
    let (mut w, mut p) = garden();
    for key in [(0, 1), (1, 0), (1, 1)] {
        w.insert_generated_chunk(key, vec![AIR; CHUNK_VOLUME]);
    }
    for x in 12..=18 {
        for z in 12..=18 {
            w.set_block(x, 9, z, if x < 16 { SAVANNA_GRASS } else { GRASS }, 0);
        }
    }
    w.set_block(14, 10, 14, STONE, 0);
    w.set_block(16, 10, 16, FERN, 0);
    w.set_block(17, 9, 17, SAND, 0);
    let target = (15, 9, 15);
    assert!(apply(&mut w, &mut p, target));
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 63);
    let plants = || {
        w.chunks
            .values()
            .flat_map(|c| &c.data)
            .filter(|&&id| id == TALL_GRASS || is_flower_block(id))
            .count()
    };
    assert!((1..13).contains(&plants()));
    p.set_mode(GameMode::Creative);
    for _ in 0..64 {
        if !apply(&mut w, &mut p, target) {
            break;
        }
    }
    let (mut grass, mut flowers) = (0, 0);
    for x in 12..=18 {
        for z in 12..=18 {
            let id = w.get_block(x, 10, z);
            match (x, z) {
                (14, 14) => assert_eq!(id, STONE),
                (16, 16) => assert_eq!(id, FERN),
                (17, 17) => assert_eq!(id, AIR),
                (14..=17, 14..=17) if is_flower_block(id) => flowers += 1,
                (14..=17, 14..=17) => {
                    assert_eq!(id, TALL_GRASS);
                    grass += 1;
                }
                _ => assert_eq!(id, AIR),
            }
        }
    }
    assert!(grass > 0 && flowers > 0);
    p.set_mode(GameMode::Survival);
    assert!(!apply(&mut w, &mut p, target));
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 63);
}

#[test]
fn every_flower_copies_only_itself_and_leaves_the_parent_intact() {
    let (mut w, mut p) = garden();
    p.set_mode(GameMode::Creative);
    for (id, _, _) in FLOWERS {
        for x in 5..=11 {
            for z in 5..=11 {
                w.set_block(x, 9, z, GRASS, 0);
                w.set_block(x, 10, z, AIR, 0);
            }
        }
        w.set_block(8, 10, 8, id, 0);
        for _ in 0..80 {
            if !apply(&mut w, &mut p, (8, 10, 8)) {
                break;
            }
        }
        for x in 5..=11 {
            for z in 5..=11 {
                let inside = (7..=10).contains(&x) && (7..=10).contains(&z);
                assert_eq!(w.get_block(x, 10, z), if inside { id } else { AIR });
            }
        }
    }
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 64);
}

#[test]
fn rooted_dirt_uses_the_saved_roll_and_starts_a_real_sapling_clock() {
    let (mut w, mut p) = garden();
    let target = (8, 9, 8);
    w.set_block(8, 9, 8, ROOTED_DIRT, 0);
    w.set_block(8, 10, 8, STONE, 0);
    assert!(!apply(&mut w, &mut p, target));
    assert_eq!(SurfaceSave::capture(&w, &[], &p, 0.).bone_meal_uses, 0);
    w.set_block(8, 10, 8, AIR, 0);
    let h = hit(&w, target);
    assert_eq!(p.try_bone_meal(&mut w, h), Some(BoneMealResult::Miss));
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 63);
    let save = SurfaceSave::capture(&w, &[], &p, 0.);
    assert_eq!(save.bone_meal_uses, 1);
    let mut loaded = empty();
    save.restore_world(&mut loaded);
    loaded.insert_generated_chunk((0, 0), vec![AIR; CHUNK_VOLUME]);
    p.set_mode(GameMode::Creative);
    for _ in 0..5000 {
        let result = p.try_bone_meal(&mut w, h);
        assert_eq!(p.try_bone_meal(&mut loaded, h), result);
        if result == Some(BoneMealResult::Grew) {
            break;
        }
    }
    assert!(is_sapling_block(loaded.get_block(8, 10, 8)));
    assert_eq!(loaded.get_block(8, 10, 8), w.get_block(8, 10, 8));
    assert_eq!(loaded.get_block(8, 9, 8), ROOTED_DIRT);
    assert_eq!(loaded.tree_growth((8, 10, 8)).unwrap().seconds_left, 40);
    assert!(!apply(&mut loaded, &mut p, target));
}

#[test]
fn leaves_require_a_real_path_even_at_unloaded_edges_and_new_leaves_decay() {
    let (mut w, mut p) = garden();
    let leaf = POPLAR_LEAVES_AMBER;
    w.set_block(15, 10, 8, leaf, 0);
    w.persistent_leaves.insert((15, 10, 8));
    assert!(!apply(&mut w, &mut p, (15, 10, 8)));
    w.set_block(8, 10, 8, POPLAR_LOG, 0);
    w.set_block(9, 10, 8, leaf, 0);
    w.set_block(11, 10, 8, leaf, 0);
    assert!(!apply(&mut w, &mut p, (11, 10, 8)));
    w.set_block(10, 10, 8, LEAVES, 0);
    for (x, y, z) in [(11, 9, 8), (11, 11, 8), (11, 10, 7), (11, 10, 9)] {
        w.set_block(x, y, z, STONE, 0);
    }
    p.x = 12.5;
    p.z = 8.5;
    assert!(!apply(&mut w, &mut p, (11, 10, 8)));
    p.x = 2.;
    assert!(apply(&mut w, &mut p, (11, 10, 8)));
    assert_eq!(w.get_block(12, 10, 8), leaf);
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 63);
    w.tick_plant((12, 10, 8), 0);
    assert_eq!(w.get_block(12, 10, 8), leaf);
    w.set_block(10, 10, 8, AIR, 0);
    w.tick_plant((12, 10, 8), 0);
    assert_eq!(w.get_block(12, 10, 8), AIR);
}

#[test]
fn a_real_crown_grows_a_leaf_without_advancing_the_tree_and_falls_after_reload() {
    let (mut w, mut p) = garden();
    let base = (8, 10, 8);
    w.set_block(8, 9, 8, DIRT, 0);
    w.set_block(8, 10, 8, BIRCH_SAPLING, 0);
    assert!(w.grow_sapling(base, 1));
    assert!(apply(&mut w, &mut p, (8, 12, 8)));
    assert_eq!(w.tree_stage(base), Some(TreeStage::Young));
    assert_eq!(w.tree_growth(base).unwrap().seconds_left, 80);
    let mut restored = empty();
    SurfaceSave::capture(&w, &[], &p, 0.).restore_world(&mut restored);
    restored.insert_generated_chunk((0, 0), vec![AIR; CHUNK_VOLUME]);
    let count = |w: &World| {
        w.chunks[&(0, 0)]
            .data
            .iter()
            .filter(|&&id| id == BIRCH_LEAVES)
            .count()
    };
    assert_eq!(count(&restored), 2);
    let cut = restored.fell_tree(base, 1).unwrap();
    assert_eq!(cut.removed.len(), 4);
    assert_eq!(count(&restored), 0);
}

#[test]
fn grass_stops_at_two_cells_and_remains_continuous_and_supported_after_reload() {
    for (id, medium) in [(TALL_GRASS, AIR), (WATER_GRASS, WATER)] {
        let (mut w, mut p) = garden();
        w.set_block(8, 9, 8, DIRT, 0);
        w.set_block(8, 10, 8, id, 0);
        w.set_block(8, 11, 8, WATER, 3);
        assert!(!apply(&mut w, &mut p, (8, 10, 8)));
        w.set_block(8, 11, 8, medium, 0);
        w.set_block(8, 12, 8, medium, 0);
        assert!(apply(&mut w, &mut p, (8, 10, 8)));
        assert!(!apply(&mut w, &mut p, (8, 10, 8)));
        assert!(!apply(&mut w, &mut p, (8, 11, 8)));
        assert_eq!(p.inventory.count_of(item::BONE_MEAL), 63);
        let mut loaded = empty();
        SurfaceSave::capture(&w, &[], &p, 0.).restore_world(&mut loaded);
        loaded.insert_generated_chunk((0, 0), vec![AIR; CHUNK_VOLUME]);
        assert_eq!(loaded.get_block(8, 11, 8), id);
        assert_eq!(loaded.get_block(8, 12, 8), medium);
        let mesh = loaded.build_chunk_mesh(0, 0, 1.).unwrap().cutout;
        assert_eq!(mesh.positions.iter().filter(|v| v[1] == 11.).count(), 8);
        assert_eq!(mesh.uvs[2], mesh.uvs[8]);
        p.inventory.slots[0] = Some(ItemStack::new(id.into(), 2, None));
        assert!(!apply(&mut loaded, &mut p, (8, 11, 8)));
        loaded.set_block(8, 10, 8, medium, 0);
        assert_eq!(loaded.get_block(8, 11, 8), medium);
        assert_eq!(loaded.take_detached(), [((8, 11, 8), id, 0)]);
    }
}

#[test]
fn aquatic_growth_uses_only_open_sources_and_keeps_lotus_roots_on_suitable_beds() {
    let (mut w, mut p) = garden();
    w.set_block(4, 10, 8, WATER, 0);
    w.set_block(4, 11, 8, WATER_HYACINTH, 0);
    w.set_block(5, 10, 8, WATER, 2);
    assert!(!apply(&mut w, &mut p, (4, 11, 8)));
    w.set_block(5, 10, 8, WATER, 0);
    assert!(apply(&mut w, &mut p, (4, 11, 8)));
    assert_eq!(w.get_block(5, 11, 8), WATER_HYACINTH);
    assert_eq!(w.get_block(5, 10, 8), WATER);

    w.set_block(8, 9, 8, MUD, 0);
    w.set_block(8, 10, 8, LOTUS_ROOT, 0);
    assert!(apply(&mut w, &mut p, (8, 10, 8)));
    assert_eq!(w.get_block(8, 11, 8), LOTUS_LEAF);
    assert!(apply(&mut w, &mut p, (8, 11, 8)));
    assert_eq!(w.get_block(8, 11, 8), LOTUS_FLOWER);
    w.set_block(9, 9, 8, SAND, 0);
    w.set_block(9, 10, 8, WATER, 0);
    assert!(!apply(&mut w, &mut p, (8, 11, 8)));
    w.set_block(9, 9, 8, SILT, 0);
    assert!(apply(&mut w, &mut p, (8, 11, 8)));
    assert_eq!(w.get_block(9, 10, 8), LOTUS_ROOT);
    assert_eq!(w.get_block(9, 11, 8), LOTUS_LEAF);
    w.set_block(9, 9, 8, AIR, 0);
    assert_eq!(w.get_block(9, 10, 8), WATER);
    assert_eq!(w.get_block(9, 11, 8), AIR);

    w.set_block(12, 9, 8, SAND, 0);
    w.set_block(12, 10, 8, KELP, 0);
    w.set_block(12, 11, 8, KELP, 0);
    w.set_block(12, 12, 8, WATER, 0);
    w.set_block(12, 13, 8, WATER, 1);
    assert!(apply(&mut w, &mut p, (12, 10, 8)));
    assert_eq!(w.get_block(12, 12, 8), KELP);
    assert!(!apply(&mut w, &mut p, (12, 11, 8)));
    assert_eq!(w.get_meta(12, 13, 8), 1);
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 59);
}

#[test]
fn world_limits_spectators_and_mature_crops_do_not_spend_a_dose() {
    let (mut w, mut p) = garden();
    w.set_block(8, HEIGHT - 1, 8, ROOTED_DIRT, 0);
    assert!(!apply(&mut w, &mut p, (8, HEIGHT - 1, 8)));
    w.set_block(8, 9, 8, FARMLAND, 0);
    w.set_block(8, 10, 8, CROP1, 0);
    p.set_mode(GameMode::Spectator);
    assert!(!apply(&mut w, &mut p, (8, 10, 8)));
    assert_eq!(w.get_block(8, 10, 8), CROP1);
    p.set_mode(GameMode::Survival);
    assert!(apply(&mut w, &mut p, (8, 10, 8)));
    assert_eq!(w.get_block(8, 10, 8), CROP3);
    assert!(!apply(&mut w, &mut p, (8, 10, 8)));
    assert_eq!(p.inventory.count_of(item::BONE_MEAL), 63);
}
