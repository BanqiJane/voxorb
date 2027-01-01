use voxorb_core::{
    block_ids::{block, is_plant_block, item},
    blocks::{block_def, light_opacity, ItemStack},
    crafting::{find_matching_recipe, CraftGrid},
    drops::DropManager,
    dyes::{Dye, FLOWERS},
    mobs::{MobKind, MobManager},
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    player::{GameMode, PlayerState, RayHit},
    shapes::BlockAccess,
    terrain_common::CHUNK_VOLUME,
    voyage::{SurfaceSave, TravelerSave},
    water::{is_water_replaceable, WaterSim, FLUID_FALLING, WATER_TICK_MS},
    world::World,
};

fn terrain() -> PlanetTerrain {
    PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Life, Richness::Lush, None),
        Some(153600),
    )
}

fn craft(ids: &[u16]) -> (u16, u32) {
    let mut grid = CraftGrid::default();
    for (i, &id) in ids.iter().enumerate() {
        grid[4 - i] = Some(ItemStack::new(id, 1, None));
    }
    let recipe = find_matching_recipe(&grid, 2).unwrap();
    (recipe.output_id, recipe.output_count)
}

#[test]
fn wild_flowers_and_limestone_are_harvestable() {
    let t = terrain();
    let mut seen = [false; 256];
    for z in -3..=3 {
        for x in -3..=3 {
            for &block in t.generate_chunk(x, z).iter() {
                seen[block as usize] = true;
            }
        }
    }
    let mut player = PlayerState::new([0.; 3]);
    let mut world = World::new(t);
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let ground = RayHit {
        bx: 3,
        by: 10,
        bz: 3,
        nx: 0,
        ny: 1,
        nz: 0,
        block_id: block::GRASS,
    };
    world.set_block(3, 10, 3, block::GRASS, 0);
    assert!(seen[block::LIMESTONE as usize]);
    assert!(!player.mining_rate(block::LIMESTONE).1);
    player.inventory.add(item::FLINT_PICKAXE, 1, None);
    assert!(player.mining_rate(block::LIMESTONE).1);
    assert_eq!(
        craft(&[block::LIMESTONE.into(), block::CLAY.into()]),
        (block::CEMENT.into(), 2)
    );
    for (id, name, dye) in FLOWERS {
        assert!(seen[id as usize], "missing {name}");
        assert!(is_plant_block(id) && is_water_replaceable(id));
        assert!(block_def(id).cross && !block_def(id).solid);
        assert_eq!(craft(&[id.into()]), (dye.item(), 1));
        player.inventory.slots[0] = Some(ItemStack::new(id.into(), 1, None));
        assert!(player.interact_or_place(&mut world, ground, false));
        assert!(player.inventory.slots[0].is_none());
        world.set_block(3, 11, 3, block::WATER, 0);
        assert_eq!(world.take_detached(), [((3, 11, 3), id, 0)]);
        world.set_block(3, 11, 3, block::AIR, 0);
    }
}

#[test]
fn squid_drops_ink_once_and_sources_make_the_expected_colors() {
    let world = World::new(terrain());
    let mut player = PlayerState::new([2., 100., 2.]);
    let mut mobs = MobManager::new(7);
    mobs.spawn_passive = false;
    mobs.spawn_mob(MobKind::Squid, 4., 99., 2.);
    mobs.mobs[0].hurt(100, 2., 2.);
    let loot = mobs.update(&world, &mut player, false, 0.05);
    assert!(matches!(loot.as_slice(), [(_, _, _, item::INK_SAC, 1..=3)]));
    assert!(mobs.update(&world, &mut player, false, 0.05).is_empty());
    assert_eq!(craft(&[loot[0].3]), (Dye::Black.item(), 1));
    assert_eq!(craft(&[block::CACTUS.into()]), (Dye::Green.item(), 1));
    assert_eq!(
        craft(&[Dye::Black.item(), Dye::White.item()]),
        (Dye::Gray.item(), 2)
    );
}

#[test]
fn all_colors_preserve_material_drops_and_survive_a_save() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let mut player = PlayerState::new([4., 190., 4.]);
    let mut drops = DropManager::new();
    for (i, dye) in Dye::ALL.into_iter().enumerate() {
        assert_eq!(Dye::from_item(dye.item()), Some(dye));
        player.inventory.add(dye.item(), 3, None);
        player.inventory.slots.swap(i, 0);
        for (z, base, result) in [
            (5, block::GLASS, dye.glass()),
            (6, block::CEMENT, dye.cement()),
        ] {
            assert_eq!(craft(&[dye.item(), base.into()]), (result.into(), 1));
            assert_eq!(light_opacity(result), light_opacity(base));
            assert_eq!(block_def(result).transparent, base == block::GLASS);
            assert!(block_def(result).solid);
            world.set_block(i as i32, 190, z, base, 0);
            let hit = RayHit {
                bx: i as i32,
                by: 190,
                bz: z,
                nx: 0,
                ny: 1,
                nz: 0,
                block_id: base,
            };
            assert!(player.interact_or_place(&mut world, hit, false));
            assert_eq!(world.get_block_raw(i as i32, 190, z), result);
            assert!(!player.interact_or_place(&mut world, hit, false));
            drops.block_loot((i as i32, 190, z), result, 0, 0);
            assert_eq!(drops.drops.last().unwrap().id, u16::from(result));
        }
        assert_eq!(player.inventory.count_of(dye.item()), 1);
    }
    let save = SurfaceSave::capture(&world, &[], &player, 0.);
    let traveler = TravelerSave::capture(&player, &Default::default(), std::iter::empty());
    let json = serde_json::to_vec(&(save, traveler)).unwrap();
    let (save, traveler): (SurfaceSave, TravelerSave) = serde_json::from_slice(&json).unwrap();
    let mut restored = World::new(terrain());
    save.restore_world(&mut restored);
    restored.ensure_chunk(0, 0);
    player.inventory.clear();
    traveler.restore(&mut player);
    for (i, dye) in Dye::ALL.into_iter().enumerate() {
        assert_eq!(restored.get_block_raw(i as i32, 190, 5), dye.glass());
        assert_eq!(restored.get_block_raw(i as i32, 190, 6), dye.cement());
        assert_eq!(player.inventory.count_of(dye.item()), 1);
    }
}

#[test]
fn wet_cement_keeps_its_color_when_mined_and_saved() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let mut player = PlayerState::new([4., 190., 4.]);
    player.inventory.add(item::FLINT_PICKAXE, 1, None);
    let mut drops = DropManager::new();
    for (i, dye) in Dye::ALL.into_iter().enumerate() {
        let x = i as i32;
        world.set_block(x, 190, 5, block::WATER, 0);
        world.set_block(x, 190, 6, dye.cement(), 0);
        assert_eq!(world.get_block_raw(x, 190, 5), block::WATER);
        world.set_block(x, 190, 5, block::AIR, 0);
        let concrete = world.get_block_raw(x, 190, 6);
        assert_eq!(concrete, dye.concrete());
        let def = block_def(concrete);
        assert!(def.is_full_cube() && !def.transparent);
        assert_eq!(def.top_color, dye.swatch().rgb);
        assert_eq!(def.name, dye.swatch().concrete);
        assert!(player.mining_rate(concrete).1);
        drops.block_loot((x, 190, 6), concrete, 0, 0);
        assert_eq!(drops.drops.last().unwrap().id, u16::from(concrete));
    }
    let save = SurfaceSave::capture(&world, &[], &player, 0.);
    let mut restored = World::new(terrain());
    save.restore_world(&mut restored);
    restored.ensure_chunk(0, 0);
    for (i, dye) in Dye::ALL.into_iter().enumerate() {
        assert_eq!(restored.get_block_raw(i as i32, 190, 6), dye.concrete());
    }
}

#[test]
fn water_hardens_all_six_faces_but_not_diagonals_or_dry_neighbors() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let faces = [
        (7, 20, 8),
        (9, 20, 8),
        (8, 19, 8),
        (8, 21, 8),
        (8, 20, 7),
        (8, 20, 9),
    ];
    for (x, y, z) in faces {
        world.set_block(x, y, z, block::CEMENT, 0);
    }
    world.set_block(9, 20, 9, Dye::Black.cement(), 0);
    world.set_block(8, 20, 8, block::LAVA, 0);
    for (x, y, z) in faces {
        assert_eq!(world.get_block_raw(x, y, z), block::CEMENT);
    }
    world.set_block(8, 20, 8, block::WATER, 0);
    for (x, y, z) in faces {
        assert_eq!(world.get_block_raw(x, y, z), block::CONCRETE);
    }
    assert_eq!(world.get_block_raw(9, 20, 9), Dye::Black.cement());
    assert!(world.take_detached().is_empty());
}

#[test]
fn flowing_and_falling_water_harden_cement_as_they_arrive() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    world.set_block(8, 18, 8, Dye::Blue.cement(), 0);
    world.set_block(10, 20, 8, Dye::Red.cement(), 0);
    world.set_block(8, 20, 8, block::WATER, 0);
    let mut sim = WaterSim::new();
    sim.on_block_change(&mut world, 8, 20, 8, 0);
    sim.process(&mut world, 50, false);
    assert_eq!(world.get_block_raw(8, 18, 8), Dye::Blue.cement());
    assert_eq!(world.get_block_raw(10, 20, 8), Dye::Red.cement());
    sim.process(&mut world, 50 + WATER_TICK_MS, false);
    assert_eq!(world.get_meta(8, 19, 8), FLUID_FALLING);
    assert_eq!(world.get_meta(9, 20, 8), 1);
    assert_eq!(world.get_block_raw(8, 18, 8), Dye::Blue.concrete());
    assert_eq!(world.get_block_raw(10, 20, 8), Dye::Red.concrete());
}

#[test]
fn placing_cement_into_a_single_water_cell_cures_it_immediately() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let mut player = PlayerState::new([2., 20., 3.]);
    player.inventory.add(Dye::Lime.cement().into(), 1, None);
    world.set_block(4, 19, 3, block::STONE, 0);
    world.set_block(4, 20, 3, block::WATER, 3);
    let hit = RayHit {
        bx: 4,
        by: 19,
        bz: 3,
        nx: 0,
        ny: 1,
        nz: 0,
        block_id: block::STONE,
    };
    assert!(player.interact_or_place(&mut world, hit, false));
    assert_eq!(world.get_block_raw(4, 20, 3), Dye::Lime.concrete());
    assert_eq!(world.get_meta(4, 20, 3), 0);
    assert!(player.inventory.slots[0].is_none());
}

#[test]
fn saved_cement_hardens_across_chunk_edges_in_either_load_order() {
    for first in [0, 1] {
        let mut world = World::new(terrain());
        // A save from before concrete existed can contain an already-wet pair.
        world.set_block(15, 190, 2, Dye::Cyan.cement(), 0);
        world.set_block(16, 190, 2, block::WATER, 4);
        for cx in [first, 1 - first] {
            world.insert_generated_chunk((cx, 0), vec![block::AIR; CHUNK_VOLUME]);
        }
        assert_eq!(world.get_block_raw(15, 190, 2), Dye::Cyan.concrete());
        assert_eq!(world.get_meta(16, 190, 2), 4);
        assert_eq!(world.edits[&(0, 0)][&(15, 190, 2)], Dye::Cyan.concrete());
        assert_eq!(
            world.map_columns[&(0, 0)][2 * 16 + 15] as u8,
            Dye::Cyan.concrete()
        );
    }
}

#[test]
fn adjacent_panes_have_no_internal_faces_even_when_colors_differ() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    world.set_block(5, 100, 5, block::GLASS, 0);
    world.set_block(6, 100, 5, Dye::Blue.glass(), 0);
    world.set_block(7, 100, 5, Dye::Red.glass(), 0);
    let mesh = world.build_chunk_mesh(0, 0, 1.).unwrap();
    assert!(mesh.opaque.is_empty());
    assert_eq!(mesh.transparent.positions.len(), 14 * 4);
}

#[test]
fn recoloring_checks_material_and_game_mode_before_consuming_dye() {
    let mut world = World::new(terrain());
    world.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let mut player = PlayerState::new([2., 10., 2.]);
    player.inventory.add(Dye::Blue.item(), 1, None);
    let hit = RayHit {
        bx: 4,
        by: 10,
        bz: 2,
        nx: 0,
        ny: 1,
        nz: 0,
        block_id: block::LIMESTONE,
    };
    world.set_block(4, 10, 2, block::LIMESTONE, 0);
    assert!(!player.interact_or_place(&mut world, hit, false));
    world.set_block(4, 10, 2, Dye::Red.cement(), 0);
    player.set_mode(GameMode::Spectator);
    assert!(!player.interact_or_place(&mut world, hit, false));
    player.set_mode(GameMode::Creative);
    assert!(player.interact_or_place(&mut world, hit, false));
    assert_eq!(world.get_block_raw(4, 10, 2), Dye::Blue.cement());
    assert_eq!(player.inventory.count_of(Dye::Blue.item()), 1);
}
