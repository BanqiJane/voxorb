use voxorb_core::{
    block_ids::{
        block, is_block_id, is_ore_block, item, leaves_to_sapling, LEAVES_BLOCKS, LOG_BLOCKS,
    },
    blocks::{block_def, ItemStack, ToolKind},
    crafting::{
        all_recipes, find_matching_recipe, match_at, take_at, CraftGrid, RecipeKind, Station,
    },
    drops::DropManager,
    inventory::Inventory,
    player::PlayerState,
};

#[test]
fn ordinary_blocks_still_return_themselves() {
    let mut drops = DropManager::new();
    for id in 1..=u8::MAX {
        if !is_block_id(id.into())
            || !block_def(id).hard.is_finite()
            || is_ore_block(id)
            || matches!(id, block::GRAVEL | block::CROP1..=block::CROP3)
        {
            continue;
        }
        // A lit lamp is the switched-on state of the same item.
        let expected = if id == block::LAMP_ON {
            block::LAMP_OFF
        } else {
            id
        };
        for tick in 0..32 {
            drops.block_loot((0, 0, 0), id, 0, tick);
            assert_eq!(drops.drops.len(), 1, "block {id}, tick {tick}");
            let drop = drops.drops.pop().unwrap();
            assert_eq!(
                (drop.id, drop.count),
                (expected.into(), 1),
                "block {id}, tick {tick}"
            );
        }
    }
}

fn single(id: u16, count: u32) -> CraftGrid {
    let mut grid = CraftGrid::default();
    grid[0] = Some(ItemStack::new(id, count, None));
    grid
}

#[test]
fn ore_and_gravel_loot_respect_tools_and_never_need_a_grid() {
    let mut drops = DropManager::new();
    for (id, output) in [
        (block::COAL_ORE, item::COAL),
        (block::DEEPSLATE_COAL_ORE, item::COAL),
        (block::DIAMOND_ORE, item::DIAMOND),
        (block::DEEPSLATE_DIAMOND_ORE, item::DIAMOND),
        (block::IRON_ORE, item::RAW_IRON),
        (block::DEEPSLATE_IRON_ORE, item::RAW_IRON),
        (block::GOLD_ORE, item::RAW_GOLD),
        (block::DEEPSLATE_GOLD_ORE, item::RAW_GOLD),
        (block::COPPER_ORE, item::RAW_COPPER),
        (block::DEEPSLATE_COPPER_ORE, item::RAW_COPPER),
        (block::ALUMINUM_ORE, item::RAW_ALUMINUM),
        (block::DEEPSLATE_ALUMINUM_ORE, item::RAW_ALUMINUM),
    ] {
        let mut counts = [false; 5];
        for tick in 0..10000 {
            drops.block_loot((2, 9, 1), id, 0, tick);
            let d = drops.drops.pop().unwrap();
            assert_eq!(d.id, output);
            counts[(d.count - 1) as usize] = true;
        }
        assert!(counts.into_iter().all(|v| v));
        assert!(!all_recipes().iter().any(|r| r.output_id == u16::from(id)
            || r.ingredients().iter().any(|i| i.0 == u16::from(id))));
    }
    assert!(find_matching_recipe(&single(block::GRAVEL.into(), 1), 3).is_none());
    for tool in [None, Some(ToolKind::Pickaxe), Some(ToolKind::Shovel)] {
        let mut seen = [false; 6];
        for tick in 0..512 {
            drops.harvest((0, 1, 2), block::GRAVEL, 0, tick, tool);
            let d = drops.drops.pop().unwrap();
            if d.id == item::FLINT {
                seen[d.count as usize] = true;
            } else {
                assert_eq!((d.id, d.count), (u16::from(block::GRAVEL), 1));
                seen[0] = true;
            }
        }
        assert!(seen[0]);
        assert!(seen[1..]
            .iter()
            .all(|&v| v == (tool != Some(ToolKind::Shovel))));
    }
}

fn craft_one(inv: &mut Inventory, station: Station, output: u16) {
    let mut grid = CraftGrid::default();
    let r = all_recipes()
        .iter()
        .find(|r| r.output_id == output && r.available(inv, &grid, station, false).is_ok())
        .unwrap();
    r.fill_grid(inv, &mut grid, station).unwrap();
    let mut held = None;
    assert_eq!(
        take_at(inv, &mut grid, station, &mut held, false, 0),
        Ok(r.output_count)
    );
    assert_eq!(inv.add_stack(&held.unwrap()), 0);
    for stack in grid.iter().flatten() {
        assert_eq!(inv.add_stack(stack), 0);
    }
}

#[test]
fn flint_and_logs_unlock_cutting_tools_and_both_machines() {
    use Station::*;
    let mut player = PlayerState::new([0.; 3]);
    assert!(!player.mining_rate(block::STONE).1);
    let inv = &mut player.inventory;
    inv.add(item::FLINT, 6, None);
    inv.add(item::STICK, 5, None);
    inv.add(block::LOG.into(), 2, None);
    assert!(!all_recipes()
        .iter()
        .any(|r| r.output_id == u16::from(block::CUTTER)
            && r.available(inv, &CraftGrid::default(), Pocket, false)
                .is_ok()));
    craft_one(inv, Pocket, item::FLINT_AXE);
    craft_one(inv, Pocket, block::PLANKS.into());
    craft_one(inv, Pocket, block::CRAFTING_TABLE.into());
    craft_one(inv, Workbench, item::FLINT_PICKAXE);
    player.selected_slot = inv
        .slots
        .iter()
        .position(|s| s.as_ref().is_some_and(|s| s.id == item::FLINT_PICKAXE))
        .unwrap();
    assert!(player.mining_rate(block::STONE).1);
    assert!(!player.mining_rate(block::IRON_ORE).1);
    let inv = &mut player.inventory;
    inv.add(block::STONE.into(), 14, None);
    craft_one(inv, Workbench, block::FURNACE.into());
    craft_one(inv, Workbench, item::STONE_PICKAXE);
    player.selected_slot = inv
        .slots
        .iter()
        .position(|s| s.as_ref().is_some_and(|s| s.id == item::STONE_PICKAXE))
        .unwrap();
    assert!(player.mining_rate(block::IRON_ORE).1);
    let inv = &mut player.inventory;
    let cutter = all_recipes()
        .iter()
        .find(|r| r.output_id == u16::from(block::CUTTER))
        .unwrap();
    assert!(cutter
        .available(inv, &CraftGrid::default(), Workbench, false)
        .is_err());
    for (raw, ingot) in [
        (item::RAW_IRON, item::IRON_INGOT),
        (item::RAW_COPPER, item::COPPER_INGOT),
        (item::RAW_GOLD, item::GOLD_INGOT),
        (item::RAW_ALUMINUM, item::ALUMINUM_INGOT),
    ] {
        inv.add(raw, 4, None);
        inv.add(item::COAL, 1, None);
        let r = all_recipes()
            .iter()
            .find(|r| matches!(r.kind,RecipeKind::Smelt{input:(src,4),..} if src==raw))
            .unwrap();
        assert_eq!(r.smelt(inv, true, false), Ok(4));
        assert_eq!(inv.count_of(ingot), 4);
    }
    craft_one(inv, Workbench, block::CUTTER.into());
    assert_eq!(inv.count_of(item::IRON_INGOT), 3);
    assert_eq!(inv.count_of(block::STONE.into()), 0);
    craft_one(inv, Cutter, block::PLANKS.into());
    let mut grid = single(block::STONE.into(), 2);
    assert_eq!(take_at(inv, &mut grid, Cutter, &mut None, true, 0), Ok(2));
    craft_one(inv, Cutter, block::CROP_MILL.into());
    craft_one(inv, Workbench, item::SHEARS);
    assert_eq!(inv.count_of(item::IRON_INGOT), 1);
}

#[test]
fn only_the_mill_processes_plants_and_each_attempt_consumes_one() {
    for id in [block::TALL_GRASS, block::FERN]
        .into_iter()
        .chain(LEAVES_BLOCKS)
    {
        let expected = leaves_to_sapling(id).map(u16::from).unwrap_or(item::SEEDS);
        let mut grid = single(id.into(), 64);
        for station in [Station::Pocket, Station::Workbench, Station::Cutter] {
            assert!(match_at(&grid, station).is_none());
        }
        let mut inv = Inventory::new();
        let n = take_at(&mut inv, &mut grid, Station::Mill, &mut None, true, 321).unwrap();
        assert!((1..64).contains(&n));
        assert!(grid[0].is_none());
        assert_eq!(inv.count_of(expected), n);
    }
    let mut inv = Inventory::new();
    inv.add(block::DIRT.into(), 64 * 36, None);
    let mut grid = single(block::FERN.into(), 1);
    assert!(take_at(&mut inv, &mut grid, Station::Mill, &mut None, false, 44).is_err());
    assert!(grid[0].is_some());
}

#[test]
fn cutter_products_stay_exclusive_except_the_starter_bench() {
    for r in all_recipes()
        .iter()
        .filter(|r| r.station == Station::Cutter)
    {
        let mut inv = Inventory::new();
        for (id, n) in r.ingredients() {
            inv.add(id, n, None);
        }
        let mut grid = CraftGrid::default();
        r.fill_grid(&mut inv, &mut grid, Station::Cutter).unwrap();
        assert!(find_matching_recipe(&grid, 3).is_none(), "{r:?}");
        // A larger pattern (e.g. a door) can also have four planks in its top-left corner.
        if let Some(pocket) = find_matching_recipe(&grid, 2) {
            assert_eq!(pocket.output_id, u16::from(block::CRAFTING_TABLE), "{r:?}");
        }
    }
}

#[test]
fn four_slot_planks_accept_any_axe_and_log_but_only_charge_on_success() {
    for axe in [
        item::FLINT_AXE,
        item::STONE_AXE,
        item::IRON_AXE,
        item::DIAMOND_AXE,
    ] {
        for log in LOG_BLOCKS {
            let mut grid = CraftGrid::default();
            grid[4] = Some(ItemStack::new(axe, 1, Some(2)));
            grid[1] = Some(ItemStack::new(log.into(), 3, None));
            let mut inv = Inventory::new();
            let mut held = Some(ItemStack::new(block::PLANKS.into(), 61, None));
            let before = grid.clone();
            assert!(match_at(&grid, Station::Workbench).is_none());
            assert!(match_at(&grid, Station::Cutter).is_none());
            assert!(take_at(&mut inv, &mut grid, Station::Pocket, &mut held, false, 0).is_err());
            assert_eq!(grid, before);
            held = None;
            for remaining in [1, 0] {
                assert_eq!(
                    take_at(&mut inv, &mut grid, Station::Pocket, &mut held, false, 0),
                    Ok(4)
                );
                assert_eq!(
                    grid[4].as_ref().and_then(|s| s.dur),
                    (remaining != 0).then_some(remaining)
                );
            }
            assert_eq!(held, Some(ItemStack::new(block::PLANKS.into(), 8, None)));
            assert_eq!(grid[1].as_ref().unwrap().count, 1);
            assert!(match_at(&grid, Station::Pocket).is_none());
        }
    }
}

#[test]
fn recipe_book_and_bulk_splitting_keep_wear_species_and_spare_axes_intact() {
    let mut inv = Inventory::new();
    inv.add(item::IRON_AXE, 1, Some(3));
    inv.add(block::BIRCH_LOG.into(), 2, None);
    inv.add(item::STONE_AXE, 1, Some(7));
    inv.add(block::JUNGLE_LOG.into(), 4, None);
    let mut grid = CraftGrid::default();
    let split = all_recipes()
        .iter()
        .find(|r| matches!(r.kind, RecipeKind::SplitLog))
        .unwrap();
    split
        .fill_grid(&mut inv, &mut grid, Station::Pocket)
        .unwrap();
    assert_eq!(grid[0].as_ref().unwrap().dur, Some(3));
    assert_eq!(
        take_at(&mut inv, &mut grid, Station::Pocket, &mut None, true, 0),
        Ok(8)
    );
    assert_eq!(grid[0], Some(ItemStack::new(item::IRON_AXE, 1, Some(1))));
    assert_eq!(inv.count_of(block::JUNGLE_LOG.into()), 4);
    split
        .fill_grid(&mut inv, &mut grid, Station::Pocket)
        .unwrap();
    assert_eq!(grid[0].as_ref().unwrap().dur, Some(1));
    assert_eq!(
        take_at(&mut inv, &mut grid, Station::Pocket, &mut None, true, 0),
        Ok(4)
    );
    assert!(grid.iter().all(Option::is_none));
    assert_eq!(inv.count_of(block::PLANKS.into()), 12);
    assert_eq!(inv.count_of(block::JUNGLE_LOG.into()), 3);
    assert!(inv
        .slots
        .contains(&Some(ItemStack::new(item::STONE_AXE, 1, Some(7)))));
}

#[test]
fn splitting_rejects_invalid_tools_extra_materials_and_full_inventory() {
    let mut grid = single(block::LOG.into(), 5);
    for (id, dur) in [
        (item::FLINT_PICKAXE, Some(1)),
        (item::FLINT_AXE, Some(0)),
        (item::STICK, None),
    ] {
        grid[3] = Some(ItemStack::new(id, 1, dur));
        assert!(match_at(&grid, Station::Pocket).is_none());
    }
    grid[3] = Some(ItemStack::new(item::STONE_AXE, 1, Some(4)));
    grid[4] = Some(ItemStack::new(item::STICK, 1, None));
    assert!(match_at(&grid, Station::Pocket).is_none());
    grid[4] = None;
    let mut inv = Inventory::new();
    inv.add(block::PLANKS.into(), 61, None);
    inv.add(block::DIRT.into(), 64 * 35, None);
    let before = grid.clone();
    assert!(take_at(&mut inv, &mut grid, Station::Pocket, &mut None, true, 0).is_err());
    assert_eq!(grid, before);
    inv.consume(block::PLANKS.into(), 1);
    assert_eq!(
        take_at(&mut inv, &mut grid, Station::Pocket, &mut None, true, 0),
        Ok(4)
    );
    assert_eq!(grid[0].as_ref().unwrap().count, 4);
    assert_eq!(grid[3].as_ref().unwrap().dur, Some(3));
}
