//! Golden data from the source working tree, including changes to copper and aluminum.
//! Fixtures keep these tests independent of both Node.js and a graphical desktop.
use serde_json::json;
use voxorb_core::{
    block_ids::{block, is_block_id, is_item_id, item},
    blocks::{block_def, item_def, ItemStack},
    crafting::{all_recipes, match_at, near_furnace, take_at, RecipeKind, Station},
    inventory::Inventory,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    player::{GameMode, PlayerState},
    shapes::BlockAccess,
    voyage::{SurfaceSave, TravelerSave, VoyageStore},
    world::World,
};

#[test]
fn sparse_ids_and_all_web_recipes() {
    for id in 0..=u8::MAX {
        assert_eq!(is_block_id(id.into()), block_def(id).name != "未知方块");
    }
    for id in 0..=voxorb_core::block_ids::MAX_ITEM_ID {
        assert_eq!(is_item_id(id), item_def(id).is_some());
        assert!(!(is_block_id(id) && is_item_id(id)));
    }
    let mut expected: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("fixtures/recipes.json")).unwrap();
    assert_eq!(all_recipes().len(), expected.len());
    for r in all_recipes() {
        let (kind, layout) = match &r.kind {
            RecipeKind::SplitLog => ("split-log", json!(r.ingredients())),
            RecipeKind::Smelt { .. } => ("smelt", json!(r.ingredients())),
            RecipeKind::Shapeless { .. } => ("shapeless", json!(r.ingredients())),
            RecipeKind::Shaped { pattern, .. } => (
                "shaped",
                json!(pattern
                    .iter()
                    .map(|row| row.iter().map(|c| c.unwrap_or(0)).collect::<Vec<_>>())
                    .collect::<Vec<_>>()),
            ),
        };
        let kind = match r.station {
            Station::Cutter => {
                if kind == "shaped" {
                    "cut-shaped"
                } else {
                    "cut"
                }
            }
            Station::Mill => "mill",
            _ => kind,
        };
        let row = json!([kind, [r.output_id, r.output_count], layout, r.categories]);
        let i = expected
            .iter()
            .position(|v| *v == row)
            .unwrap_or_else(|| panic!("unexpected recipe {row}"));
        expected.swap_remove(i);
        if r.is_smelt() {
            continue;
        }
        for station in [
            Station::Pocket,
            Station::Workbench,
            Station::Cutter,
            Station::Mill,
        ] {
            let mut inventory = Inventory::new();
            for (id, n) in r.ingredients() {
                assert_eq!(inventory.add(id, n, None), 0);
            }
            let mut grid = Default::default();
            let result = r.fill_grid(&mut inventory, &mut grid, station);
            assert_eq!(result.is_ok(), r.fits(station));
            if result.is_err() {
                continue;
            }
            let matched = match_at(&grid, station).unwrap();
            assert!(std::ptr::eq(r, matched), "{r:?} matched {matched:?}");
            if station == Station::Mill {
                assert!(r.mill_chance().is_some());
                continue;
            }
            let mut cursor = None;
            assert_eq!(
                take_at(&mut inventory, &mut grid, station, &mut cursor, false, 0),
                Ok(r.output_count)
            );
            assert_eq!(
                cursor,
                Some(ItemStack::new(r.output_id, r.output_count, None))
            );
            if matches!(r.kind, RecipeKind::SplitLog) {
                let axe = grid[0].take().unwrap();
                assert_eq!(axe.id, item::FLINT_AXE);
                assert_eq!(
                    axe.dur,
                    Some(voxorb_core::blocks::tool_durability(axe.id) - 1)
                );
            }
            assert!(grid.iter().all(Option::is_none));
        }
    }
    assert!(expected.is_empty());
}

#[test]
fn smelting_checks_range_and_returns_bucket_after_coal() {
    struct Furnace;
    impl BlockAccess for Furnace {
        fn get_block(&self, x: i32, y: i32, z: i32) -> u8 {
            if (x, y, z) == (-5, 12, 4) {
                block::FURNACE
            } else {
                block::AIR
            }
        }
        fn get_meta(&self, _: i32, _: i32, _: i32) -> u8 {
            0
        }
    }
    assert!(near_furnace(&Furnace, -0.1, 7.0, 0.0));
    assert!(!near_furnace(&Furnace, 0.1, 7.0, 0.0));
    let r = all_recipes()
        .iter()
        .find(|r| r.is_smelt() && r.output_id == item::COPPER_INGOT)
        .unwrap();
    let mut inv = Inventory::new();
    inv.add(item::RAW_COPPER, 12, None);
    inv.add(item::IRON_BUCKET_LAVA, 1, None);
    inv.add(item::COAL, 1, None);
    assert!(r.smelt(&mut inv, false, true).is_err());
    assert_eq!(r.smelt(&mut inv, true, false), Ok(4));
    assert_eq!(inv.count_of(item::IRON_BUCKET_LAVA), 1);
    assert_eq!(r.smelt(&mut inv, true, true), Ok(4));
    assert_eq!(inv.count_of(item::IRON_BUCKET), 1);
    assert_eq!(inv.count_of(item::COPPER_INGOT), 8);
    assert_eq!(inv.count_of(item::RAW_COPPER), 4);
}

#[test]
fn full_inventory_never_duplicates_partial_crafts_and_shift_moves_preserve_durability() {
    let mut inv = Inventory::new();
    inv.add(item::IRON_HELMET, 1, Some(7));
    inv.quick_move(0);
    assert_eq!(inv.armor[0].as_ref().unwrap().dur, Some(7));
    inv.unequip(0);
    assert_eq!(inv.slots[0].as_ref().unwrap().dur, Some(7));
    inv.add(block::PLANKS.into(), 63, None);
    inv.add(block::DIRT.into(), 64 * 34, None);
    let mut grid: [Option<ItemStack>; 9] = Default::default();
    grid[0] = Some(ItemStack::new(block::LOG.into(), 1, None));
    assert!(take_at(&mut inv, &mut grid, Station::Cutter, &mut None, true, 0).is_err());
    assert_eq!(inv.count_of(block::PLANKS.into()), 63);
    assert_eq!(grid[0].as_ref().unwrap().count, 1);
    inv.clear();
    inv.add(block::LOG.into(), 4, None);
    assert_eq!(
        take_at(&mut inv, &mut grid, Station::Cutter, &mut None, true, 0),
        Ok(20)
    );
    assert_eq!(inv.count_of(block::PLANKS.into()), 20);
}

#[test]
fn original_web_checkpoint_restores_polar_pose_builds_and_slots() {
    let store = VoyageStore::from_web_json(include_bytes!("fixtures/web-v1.json")).unwrap();
    assert_eq!(store.latest_seed, 12345);
    let galaxy = &store.galaxies["12345"];
    assert_eq!(galaxy.simulation_seconds, 45.25);
    assert_eq!(galaxy.waypoint.as_ref().unwrap().planet_id, "p5");
    let traveler = galaxy.traveler.as_ref().unwrap();
    let mut player = PlayerState::new([0.0; 3]);
    traveler.restore(&mut player);
    assert_eq!(player.hp, 16);
    assert_eq!(player.mode, GameMode::Creative);
    assert_eq!(player.inventory.count_of(item::COPPER_INGOT), 6);
    assert_eq!(player.inventory.armor[0].as_ref().unwrap().dur, Some(17));
    assert_eq!(
        player.inventory.slots[player.selected_slot]
            .as_ref()
            .unwrap()
            .dur,
        Some(48)
    );
    assert_eq!(traveler.settings.render_distance, 3);
    assert!(!traveler.settings.show_minimap);
    assert!(!traveler.settings.spawn_hostile);
    let ss = &galaxy.surfaces["home/p2"];
    let mut world = World::new(PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Life, Richness::Normal, None),
        Some(153600),
    ));
    ss.restore_world(&mut world);
    ss.restore_pose(&mut player, 153600);
    assert_eq!((player.x, player.z, player.roll), (3.5, 76840.5, 0.2));
    assert!(player.flying);
    world.ensure_chunk(-1, 2);
    assert_eq!(world.get_block(-2, 165, 32), block::CHEST);
    assert_eq!(world.get_meta(-2, 165, 32), 2);
    assert_eq!(
        world.containers[&(-2, 165, 32)].slots[0]
            .as_ref()
            .unwrap()
            .id,
        item::ALUMINUM_INGOT
    );
    assert_eq!(world.containers[&(-2, 165, 32)].slots.len(), 27);
    assert_eq!(world.signs[&(-3, 165, 32)][2], "铜和铝");
    assert!(world.persistent_leaves.contains(&(-4, 165, 32)));
    let snapshot = SurfaceSave::capture(&world, &ss.boats, &player, 0.0);
    assert_eq!(snapshot.meta["-2,165,32"], 2);
    assert!(snapshot.player.unwrap().polar_chart);
    let cursor = ItemStack::new(item::DIAMOND_SWORD, 1, Some(11));
    let saved = TravelerSave::capture(&player, &traveler.settings, std::iter::once(&cursor));
    assert_eq!(player.inventory.count_of(item::DIAMOND_SWORD), 0);
    assert!(saved
        .inventory
        .iter()
        .flatten()
        .any(|st| st.id == item::DIAMOND_SWORD && st.dur == Some(11)));
}
