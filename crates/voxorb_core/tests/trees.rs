use voxorb_core::{
    block_ids::{
        block, is_leaves_block, item, leaves_to_sapling, sapling_to_species, SAPLING_BLOCKS,
    },
    growth::TreeStage,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    player::PlayerState,
    terrain_common::{tree_species_spec, CHUNK_VOLUME},
    trees::TreeKind,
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

// Use the real player interaction for every giant, including render fixtures.
fn fertilize_to_giant(w: &mut World, (x, y, z): BlockPos) -> bool {
    use voxorb_core::{
        blocks::ItemStack,
        player::{GameMode, RayHit},
    };
    let mut player = PlayerState::new([0.; 3]);
    player.set_mode(GameMode::Creative);
    player.inventory.slots[0] = Some(ItemStack::new(item::BONE_MEAL, 1, None));
    let hit = RayHit {
        bx: x,
        by: y,
        bz: z,
        nx: 0,
        ny: 1,
        nz: 0,
        block_id: w.get_block_raw(x, y, z),
    };
    for _ in 0..10000 {
        if !player.interact_or_place(w, hit, false) {
            return false;
        }
        if w.tree_stage((x, y, z)) == Some(TreeStage::Giant) {
            return true;
        }
    }
    panic!("seeded bone meal sequence never reached giant stage");
}

fn plant(w: &mut World, (x, y, z): BlockPos, sapling: u8, giant: bool) {
    for xx in x - 6..=x + 6 {
        for zz in z - 6..=z + 6 {
            let key = w.chunk_key(xx.div_euclid(16), zz.div_euclid(16));
            if !w.chunks.contains_key(&key) {
                w.insert_generated_chunk(key, vec![0; CHUNK_VOLUME]);
            }
            w.set_block(xx, y - 1, zz, block::GRASS, 0);
            w.set_block(xx, y - 2, zz, block::DIRT, 0);
        }
    }
    w.set_block(x, y, z, sapling, 0);
    w.set_block(x - 1, y - 1, z, block::COPPER_ORE, 0);
    let mut diameter = 0;
    let mut height = y;
    for stage in [
        TreeStage::Young,
        TreeStage::Branching,
        TreeStage::Mature,
        TreeStage::Giant,
    ] {
        if stage == TreeStage::Giant && !giant {
            continue;
        }
        if stage == TreeStage::Giant {
            assert!(!w.grow_sapling((x, y, z), 271));
            assert!(fertilize_to_giant(w, (x, y, z)));
        } else {
            assert!(w.grow_sapling((x, y, z), 271));
        }
        assert_eq!(w.tree_stage((x, y, z)), Some(stage));
        let terminal = stage == TreeStage::Giant
            || (stage == TreeStage::Mature && sapling == block::MANGROVE_SAPLING);
        assert_eq!(
            w.tree_growth((x, y, z)).map(|t| t.stage),
            (!terminal).then_some(stage)
        );
        let TreeKind::Trunk { diameter: next, .. } = w.tree_part((x, y, z)).unwrap().kind else {
            panic!()
        };
        let top = (y..y + 30)
            .take_while(|&h| {
                w.tree_part((x, h, z))
                    .is_some_and(|part| matches!(part.kind, TreeKind::Trunk { .. }))
            })
            .last()
            .unwrap();
        let width = if stage == TreeStage::Giant {
            next * 2
        } else {
            next
        };
        assert!(width > diameter && top > height);
        height = top;
        diameter = width;
    }
    assert_eq!(w.get_block_raw(x - 1, y - 1, z), block::COPPER_ORE);
    assert_eq!(w.get_block_raw(x, y - 1, z), block::ROOTED_DIRT);
    assert_eq!(w.get_block_raw(x, y - 2, z), block::ROOTED_DIRT);
}

#[test]
fn each_species_has_a_cut_layer_and_tapering_branches_and_rewards_its_own_wood() {
    for sapling in SAPLING_BLOCKS {
        let spec = tree_species_spec(sapling_to_species(sapling).unwrap());
        let mut yields = Vec::new();
        for giant in [false, true] {
            if giant && !spec.can_giant {
                continue;
            }
            let mut w = empty();
            plant(&mut w, (8, 190, 8), sapling, giant);
            let mut branches = 0;
            for y in 190..=220 {
                for x in 2..=14 {
                    for z in 2..=14 {
                        let pos = (x, y, z);
                        let Some(node) = w.tree_part(pos) else {
                            continue;
                        };
                        assert_eq!(node.base, (8, 190, 8));
                        if let TreeKind::Branch { diameter, .. } = node.kind {
                            assert!(diameter < 16);
                            branches += 1;
                            assert_eq!(w.tree_mining_time_factor(pos), None);
                            assert!(w.fell_tree(pos, 99).is_none());
                        }
                    }
                }
            }
            assert!(branches >= 3);
            assert_eq!(w.tree_mining_time_factor((8, 191, 8)), None);
            assert!(w.fell_tree((8, 191, 8), 99).is_none());
            let x = 8 + i32::from(giant);
            for bx in 8..=x {
                for bz in 8..=x {
                    let factor = w.tree_mining_time_factor((bx, 190, bz)).unwrap();
                    let seconds = voxorb_core::blocks::block_def(spec.log).hard * factor;
                    let expected = if giant { 12.0 } else { 7.2 };
                    assert!((seconds - expected).abs() < 0.001);
                }
            }
            let tree = w.fell_tree((x, 190, 8), 99).unwrap();
            assert!(!tree.mesh.opaque.is_empty() && !tree.mesh.leaves.is_empty());
            assert_eq!(
                tree.mesh.opaque.positions.len(),
                tree.mesh.opaque.light.len()
            );
            assert_eq!(tree.loot[0].0, spec.log as u16);
            assert_eq!(tree.loot[1].0, item::STICK);
            assert!(tree.loot.len() >= 3);
            assert!(tree.loot[2..]
                .iter()
                .all(|&(id, _)| leaves_to_sapling(id as u8) == Some(sapling)));
            assert!(tree.loot.iter().all(|&(_, n)| n > 0));
            assert!(tree
                .removed
                .iter()
                .all(|&(x, y, z)| w.get_block_raw(x, y, z) == block::AIR));
            assert_eq!(w.get_block_raw(8, 189, 8), block::ROOTED_DIRT);
            assert!(w.fell_tree((8, 190, 8), 99).is_none());
            yields.push(tree.loot[0].1);
        }
        if spec.can_giant {
            assert!(yields[1] > yields[0]);
        }
    }
}

#[test]
fn planted_giant_survives_save_and_falls_across_chart_and_chunk_edges_without_taking_buildings() {
    for (x, z) in [(15, 15), (511, 15), (15, 511)] {
        let mut w = empty();
        plant(&mut w, (x, 190, z), block::SAPLING, true);
        w.set_block(x - 1, 191, z, block::LOG, 0);
        w.set_block(x - 2, 191, z, block::LEAVES, 0);
        w.persistent_leaves.insert(w.canonical_pos(x - 2, 191, z));
        let saved = SurfaceSave::capture(&w, &[], &PlayerState::new([0.; 3]), 0.);
        let json = serde_json::to_string(&saved).unwrap();
        let mut w = empty();
        serde_json::from_str::<SurfaceSave>(&json)
            .unwrap()
            .restore_world(&mut w);
        // Only the selected quarter is resident initially.
        w.ensure_chunk((x + 1).div_euclid(16), (z + 1).div_euclid(16));
        assert_eq!(w.tree_mining_time_factor((x + 1, 191, z + 1)), None);
        assert_eq!(w.tree_mining_time_factor((x + 1, 190, z + 1)), Some(4.0));
        let tree = w.fell_tree((x + 1, 190, z + 1), 8).unwrap();
        assert_eq!(tree.pivot, [x as f32 + 1., 190., z as f32 + 1.]);
        assert!(tree.removed.len() > 100);
        assert!(tree
            .removed
            .iter()
            .all(|&(xx, _, zz)| (xx - x).abs() <= 6 && (zz - z).abs() <= 6));
        assert_eq!(w.get_block_raw(x - 1, 191, z), block::LOG);
        assert!(w.tree_part((x - 1, 191, z)).is_none());
        assert_eq!(w.get_block_raw(x - 2, 191, z), block::LEAVES);
        assert!(
            SurfaceSave::capture(&w, &[], &PlayerState::new([0.; 3]), 0.)
                .planted
                .is_empty()
        );
    }
}

#[test]
fn natural_neighbor_and_player_log_survive_felling_and_reload() {
    let mut w = World::new(PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Life, Richness::Lush, None),
        Some(1024),
    ));
    let mut pair = None;
    'search: for cx in -8..8 {
        for cz in -8..8 {
            let trees = w.terrain.distant_trees(cx, cz);
            for a in &trees {
                for b in &trees {
                    let d = (a.x - b.x).pow(2) + (a.z - b.z).pow(2);
                    if (1..=49).contains(&d) {
                        let pos = |x, z| (x, w.terrain.height_at(x, z) + 1, z);
                        pair = Some((pos(a.x, a.z), pos(b.x, b.z), a.log));
                        break 'search;
                    }
                }
            }
        }
    }
    let (a, b, log) = pair.unwrap();
    let key = World::chunk_of(a.0, a.2).0;
    w.ensure_chunk(key.0, key.1);
    assert_eq!(w.tree_part(a).unwrap().base, a);
    assert_eq!(w.tree_part(b).unwrap().base, b);
    w.set_block(a.0, a.1 + 2, a.2, log, 0);
    w.evict_far_chunks(100, 100, 0);
    w.ensure_chunk(key.0, key.1);
    let tree = w.fell_tree(a, 5).unwrap();
    assert!(tree.removed.len() > 10);
    assert_eq!(w.get_block_raw(a.0, a.1 + 2, a.2), log);
    assert_eq!(w.tree_mining_time_factor((a.0, a.1 + 2, a.2)), Some(1.0));
    w.evict_far_chunks(100, 100, 0);
    w.ensure_chunk(key.0, key.1);
    assert!(w.tree_part(a).is_none());
    assert_eq!(w.get_block_raw(a.0, a.1, a.2), block::AIR);
    assert_eq!(w.tree_part(b).unwrap().base, b);
    assert!(w.fell_tree(b, 5).is_some());
}

#[test]
fn targeting_and_collision_fit_the_narrow_trunk() {
    use voxorb_core::{
        player::raycast_block,
        shapes::{aabb_blocked, BlockAccess},
    };
    let mut w = empty();
    plant(&mut w, (8, 190, 8), block::BIRCH_SAPLING, false);
    let b = w.wood_bounds(8, 190, 8).unwrap();
    assert!(b.x0 > 0.0);
    let ray = |x| raycast_block(&w, [x, 190.5, 10.5], [0., 0., -1.], 4.);
    assert_eq!(ray(8.5).unwrap().block_id, block::BIRCH_LOG);
    assert!(ray(8. + b.x0 * 0.5).is_none());
    assert!(!aabb_blocked(
        &w,
        7.9,
        190.2,
        8.1,
        8. + b.x0 * 0.5,
        190.9,
        8.9
    ));
    assert!(aabb_blocked(&w, 7.9, 190.2, 8.1, 8.5, 190.9, 8.9));
}

fn planting_bed(wide: bool) -> World {
    let mut w = empty();
    w.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    w.chunks.get_mut(&(0, 0)).unwrap().mesh_revision = 1;
    for x in 8..=8 + i32::from(wide) {
        for z in 8..=8 + i32::from(wide) {
            w.set_block(x, 189, z, block::DIRT, 0);
        }
    }
    w.set_block(8, 190, 8, block::SAPLING, 0);
    w
}

#[test]
fn four_neighbors_grow_independently_without_merging() {
    let mut w = planting_bed(true);
    for (x, z) in [(9, 8), (9, 9), (8, 9)] {
        w.set_block(x, 190, z, block::SAPLING, 0);
    }
    assert!(w.grow_sapling((8, 190, 8), 1));
    for (x, z) in [(9, 8), (9, 9), (8, 9)] {
        assert_eq!(w.get_block_raw(x, 190, z), block::SAPLING);
        assert_eq!(w.tree_growth((x, 190, z)).unwrap().seconds_left, 40);
    }
    for tick in 0..799 {
        w.random_tick(tick, (0, 0));
    }
    // Three saplings become due together. At most one changes per tick.
    for tick in 799..=801 {
        w.random_tick(tick, (0, 0));
        let young = [(9, 8), (9, 9), (8, 9)]
            .into_iter()
            .filter(|&(x, z)| w.tree_stage((x, 190, z)) == Some(TreeStage::Young))
            .count();
        assert_eq!(young, (tick - 798) as usize);
    }
    for x in 8..10 {
        for z in 8..10 {
            let base = (x, 190, z);
            assert_eq!(w.tree_part(base).unwrap().base, base);
            assert_eq!(w.tree_growth(base).unwrap().stage, TreeStage::Young);
        }
    }
}

#[test]
fn a_single_tree_matures_in_four_minutes_and_stops_even_after_days() {
    use TreeStage::*;
    let mut w = planting_bed(true);
    let base = (8, 190, 8);
    for tick in 0..4800 {
        w.random_tick(tick, (0, 0));
        let expected = match (tick + 1) / 20 {
            0..40 => Sapling,
            40..120 => Young,
            120..240 => Branching,
            _ => Mature,
        };
        assert_eq!(w.tree_growth(base).unwrap().stage, expected);
    }
    assert!(!w.tree_growth(base).unwrap().stage.grows_naturally());
    // Only the last tick of each second advances the clock.
    for second in 1..=2 * 86400 {
        w.random_tick(4799 + second * 20, (0, 0));
    }
    assert_eq!(w.tree_stage(base), Some(Mature));
    assert_eq!(w.tree_mining_time_factor(base), Some(2.4));
    assert!(w.tree_part((9, 190, 9)).is_none());
    assert!(!w.grow_sapling(base, 0));
}

#[test]
fn growth_clock_and_seed_survive_save_eviction_and_a_blocked_crown() {
    let pos = (8, 190, 8);
    let mut w = planting_bed(false);
    assert!(w.grow_sapling(pos, 63));
    for tick in 0..220 {
        w.random_tick(tick, (0, 0));
    }
    assert_eq!(w.tree_growth(pos).unwrap().seconds_left, 69);
    let saved = SurfaceSave::capture(&w, &[], &PlayerState::new([0.; 3]), 0.);
    let json = serde_json::to_string(&saved).unwrap();
    let mut restored = empty();
    serde_json::from_str::<SurfaceSave>(&json)
        .unwrap()
        .restore_world(&mut restored);
    for tick in 220..1200 {
        restored.random_tick(tick, (0, 0));
    }
    assert_eq!(restored.tree_growth(pos).unwrap().seconds_left, 69);
    restored.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    restored.chunks.get_mut(&(0, 0)).unwrap().mesh_revision = 1;
    restored.set_block(8, 193, 8, block::STONE, 0);
    let old = restored.chunks[&(0, 0)].data.clone();
    for tick in 1200..2600 {
        restored.random_tick(tick, (0, 0));
    }
    assert_eq!(old, restored.chunks[&(0, 0)].data);
    assert_eq!(restored.tree_growth(pos).unwrap().seconds_left, 0);
    restored.set_block(8, 193, 8, block::AIR, 0);
    for tick in 2600..2620 {
        restored.random_tick(tick, (0, 0));
    }
    assert_eq!(
        restored.tree_growth(pos).unwrap().stage,
        TreeStage::Branching
    );
    assert!(restored.grow_sapling(pos, 999));
    assert!(w.grow_sapling(pos, 63));
    assert!(w.grow_sapling(pos, 63));
    assert_eq!(w.chunks[&(0, 0)].data, restored.chunks[&(0, 0)].data);
}

#[test]
fn bone_meal_advances_one_stage_per_success_and_early_cut_cancels_growth() {
    use voxorb_core::{
        blocks::ItemStack,
        player::{GameMode, RayHit},
    };
    let mut w = planting_bed(false);
    let mut player = PlayerState::new([5., 190., 8.]);
    player.set_mode(GameMode::Survival);
    player.inventory.slots[0] = Some(ItemStack::new(item::BONE_MEAL, 4, None));
    let apply = |w: &mut World, p: &mut PlayerState, y| {
        let hit = RayHit {
            bx: 8,
            by: y,
            bz: 8,
            nx: 0,
            ny: 1,
            nz: 0,
            block_id: w.get_block_raw(8, y, 8),
        };
        p.interact_or_place(w, hit, false)
    };
    assert!(apply(&mut w, &mut player, 190));
    assert_eq!(w.tree_growth((8, 190, 8)).unwrap().stage, TreeStage::Young);
    w.set_block(8, 193, 8, block::STONE, 0);
    // Aim at the upper trunk. Bone meal on the tuft now grows leaves only.
    assert!(!apply(&mut w, &mut player, 191));
    assert_eq!(player.inventory.slots[0].as_ref().unwrap().count, 3);
    w.set_block(8, 193, 8, block::AIR, 0);
    assert!(apply(&mut w, &mut player, 191));
    assert_eq!(w.tree_growth((8, 190, 8)).unwrap().stage, TreeStage::Young);
    assert_eq!(player.inventory.slots[0].as_ref().unwrap().count, 2);
    assert!(apply(&mut w, &mut player, 191));
    assert_eq!(
        w.tree_growth((8, 190, 8)).unwrap().stage,
        TreeStage::Branching
    );
    assert_eq!(player.inventory.slots[0].as_ref().unwrap().count, 1);
    assert!(w.fell_tree((8, 190, 8), 42).is_some());
    assert!(w.tree_growth((8, 190, 8)).is_none());
    for tick in 0..4800 {
        w.random_tick(tick, (0, 0));
    }
    assert_eq!(w.get_block_raw(8, 190, 8), block::AIR);
    assert_eq!(w.get_block_raw(8, 189, 8), block::ROOTED_DIRT);
}

#[test]
fn legacy_tree_timers_rescale_once_and_keep_blocked_trees_due() {
    let pos = (8, 190, 8);
    let w = planting_bed(false);
    let player = PlayerState::new([0.; 3]);
    let mut old = serde_json::to_value(SurfaceSave::capture(&w, &[], &player, 0.)).unwrap();
    old.as_object_mut().unwrap().remove("bone_meal_uses");
    old["growing"][0][1]
        .as_object_mut()
        .unwrap()
        .remove("stage_duration");
    for remaining in [0, 7, 20] {
        old["growing"][0][1]["seconds_left"] = serde_json::json!(remaining);
        let save = serde_json::from_value::<SurfaceSave>(old.clone()).unwrap();
        let mut current = empty();
        save.restore_world(&mut current);
        assert_eq!(
            current.tree_growth(pos).unwrap().seconds_left,
            remaining * 2
        );
        let mut resumed = empty();
        SurfaceSave::capture(&current, &[], &player, 0.).restore_world(&mut resumed);
        assert_eq!(
            resumed.tree_growth(pos).unwrap().seconds_left,
            remaining * 2
        );
    }
}

#[test]
fn bone_meal_can_miss_without_resetting_the_clock_and_retries_survive_reload() {
    use voxorb_core::{
        blocks::ItemStack,
        player::{GameMode, RayHit},
    };
    use TreeStage::*;
    assert_eq!(
        [Sapling, Young, Branching, Mature, Giant].map(TreeStage::bone_meal_percent),
        [40., 30., 20., 0.5, 0.]
    );
    let mut w = planting_bed(true);
    let base = (8, 190, 8);
    let mut player = PlayerState::new([5., 190., 8.]);
    player.set_mode(GameMode::Survival);
    player.inventory.slots[0] = Some(ItemStack::new(item::BONE_MEAL, 10, None));
    let apply = |w: &mut World, p: &mut PlayerState| {
        let hit = RayHit {
            bx: 8,
            by: 190,
            bz: 8,
            nx: 0,
            ny: 1,
            nz: 0,
            block_id: w.get_block_raw(8, 190, 8),
        };
        p.interact_or_place(w, hit, false)
    };
    for stage in [Young, Young, Branching, Branching, Branching, Mature] {
        assert!(apply(&mut w, &mut player));
        assert_eq!(w.tree_growth(base).unwrap().stage, stage);
    }
    for tick in 0..100 {
        w.random_tick(tick, (0, 0));
    }
    let before = w.chunks[&(0, 0)].data.clone();
    // A blocked footprint takes no bone meal, even for a rare success roll.
    w.set_block(9, 190, 9, block::STONE, 0);
    assert!(!apply(&mut w, &mut player));
    assert_eq!(player.inventory.slots[0].as_ref().unwrap().count, 4);
    w.set_block(9, 190, 9, block::AIR, 0);
    assert!(apply(&mut w, &mut player));
    assert_eq!(before, w.chunks[&(0, 0)].data);
    assert_eq!(w.tree_stage(base), Some(Mature));
    assert_eq!(player.inventory.slots[0].as_ref().unwrap().count, 3);
    let mut saved = SurfaceSave::capture(&w, &[], &player, 0.);
    assert_eq!(saved.bone_meal_uses, 7);
    // Skip forward to the first successful giant roll for this world seed.
    saved.bone_meal_uses = 597;
    let mut restored = empty();
    let json = serde_json::to_string(&saved).unwrap();
    serde_json::from_str::<SurfaceSave>(&json)
        .unwrap()
        .restore_world(&mut restored);
    restored.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    assert_eq!(restored.tree_stage(base), Some(Mature));
    assert!(apply(&mut restored, &mut player));
    assert!(restored.tree_growth(base).is_none());
    assert_eq!(restored.tree_part((9, 190, 9)).unwrap().base, base);
    assert_eq!(restored.tree_stage((9, 190, 9)), Some(Giant));
    assert!(!apply(&mut restored, &mut player));
    assert_eq!(player.inventory.slots[0].as_ref().unwrap().count, 2);
}

#[test]
fn giant_chooses_a_clear_corner_and_preserves_adjacent_buildings() {
    let mut w = planting_bed(true);
    for x in 7..=9 {
        for z in 7..=9 {
            w.set_block(x, 189, z, block::DIRT, 0);
        }
    }
    let base = (8, 190, 8);
    for _ in 0..3 {
        assert!(w.grow_sapling(base, 271));
    }
    let old_crown = w.tree_part((8, 194, 8)).unwrap();
    for (x, z) in [(7, 8), (9, 8), (8, 9)] {
        w.set_block(x, 190, z, block::LOG, 0);
    }
    assert!(!fertilize_to_giant(&mut w, base));
    assert_eq!(w.tree_part((8, 194, 8)), Some(old_crown));
    w.set_block(7, 190, 8, block::AIR, 0);
    assert!(fertilize_to_giant(&mut w, base));
    assert_eq!(w.tree_part((7, 190, 7)).unwrap().base, base);
    let felled = w.fell_tree((7, 190, 7), 42).unwrap();
    assert_eq!(felled.pivot, [8., 190., 8.]);
    assert_eq!(w.get_block_raw(9, 190, 8), block::LOG);
    assert_eq!(w.get_block_raw(8, 190, 9), block::LOG);
    for y in 190..220 {
        for x in 2..=14 {
            for z in 2..=14 {
                assert!(w.tree_part((x, y, z)).is_none());
            }
        }
    }
}

#[test]
fn immature_trees_drop_sticks_and_leaves_even_after_reload() {
    let seed = (0..100_000)
        .find(|s| voxorb_core::noise::hash3(8, 190, 8, s ^ 0x4a53) < 0.01)
        .unwrap();
    let mut w = planting_bed(false);
    let base = (8, 190, 8);
    for stage in [TreeStage::Young, TreeStage::Branching] {
        assert!(w.grow_sapling(base, 271));
        let save = SurfaceSave::capture(&w, &[], &PlayerState::new([0.; 3]), 0.);
        let mut restored = empty();
        save.restore_world(&mut restored);
        restored.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
        assert_eq!(restored.tree_growth(base).unwrap().stage, stage);
        let tree = restored.fell_tree(base, seed).unwrap();
        assert!(
            matches!(tree.loot.as_slice(), [(item::STICK, 1..), (id, 1..)] if is_leaves_block(*id as u8))
        );
    }
}

#[test]
fn giant_trees_return_leaves_instead_of_saplings() {
    let mut w = empty();
    plant(&mut w, (8, 190, 8), block::SAPLING, true);
    let tree = w.fell_tree((9, 190, 9), 4).unwrap();
    assert_eq!(tree.loot.len(), 3);
    assert_eq!(tree.loot[2].0, u16::from(block::LEAVES));
}

#[test]
fn obsolete_mature_and_forest_timers_cannot_trigger_giants_on_load() {
    let base = (8, 190, 8);
    let mut w = planting_bed(true);
    for _ in 0..3 {
        assert!(w.grow_sapling(base, 271));
    }
    let save = SurfaceSave::capture(&w, &[], &PlayerState::new([0.; 3]), 0.);
    for tracked in [true, false] {
        let mut legacy = serde_json::to_value(&save).unwrap();
        legacy["forest_seconds"] = serde_json::json!([[[0, 0], 86400]]);
        if tracked {
            legacy["growing"][0][1]["seconds_left"] = 1.into();
            legacy["growing"][0][1]["stage_duration"] = 86400.into();
        } else {
            legacy["growing"] = serde_json::json!([]);
        }
        let mut resumed = empty();
        serde_json::from_value::<SurfaceSave>(legacy)
            .unwrap()
            .restore_world(&mut resumed);
        resumed.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
        resumed.chunks.get_mut(&(0, 0)).unwrap().mesh_revision = 1;
        for tick in 0..2400 {
            resumed.random_tick(tick, (0, 0));
        }
        assert_eq!(resumed.tree_stage(base), Some(TreeStage::Mature));
        assert!(!resumed.grow_sapling(base, 271));
        assert!(fertilize_to_giant(&mut resumed, base));
        assert_eq!(resumed.tree_stage((9, 190, 9)), Some(TreeStage::Giant));
        assert!(resumed.tree_growth(base).is_none());
        assert!(resumed
            .fell_tree(base, 271)
            .unwrap()
            .loot
            .iter()
            .any(|&(id, _)| id == block::LOG as u16));
    }
}

#[test]
fn already_merged_legacy_trees_also_need_bone_meal_to_finish() {
    use voxorb_core::trees::TreePart;
    let base = (8, 190, 8);
    let w = planting_bed(true);
    let mut save = SurfaceSave::capture(&w, &[], &PlayerState::new([0.; 3]), 0.);
    for x in 8..=9 {
        for z in 8..=9 {
            save.edits
                .get_mut("0|0")
                .unwrap()
                .insert(format!("{x},190,{z}"), block::LOG);
            let corner = [(2 * x - 17) as i8, (2 * z - 17) as i8];
            save.planted.push((
                (x, 190, z),
                TreePart {
                    base,
                    kind: TreeKind::Trunk {
                        diameter: 5,
                        corner,
                    },
                },
            ));
        }
    }
    let mut legacy = serde_json::to_value(&save).unwrap();
    let clock = &mut legacy["growing"][0][1];
    clock["giant"] = true.into();
    clock["stage"] = "Young".into();
    clock["seconds_left"] = 57.into();
    clock["stage_duration"] = 80.into();
    let mut loaded = empty();
    serde_json::from_value::<SurfaceSave>(legacy)
        .unwrap()
        .restore_world(&mut loaded);
    loaded.insert_generated_chunk((0, 0), vec![block::AIR; CHUNK_VOLUME]);
    let hit = (9, 190, 9);
    assert_eq!(loaded.tree_growth(hit).unwrap().seconds_left, 57);
    for stage in [TreeStage::Branching, TreeStage::Tall, TreeStage::Giant] {
        if stage == TreeStage::Giant {
            assert!(!loaded.grow_sapling(hit, 4));
            assert_eq!(
                loaded.tree_growth(hit).unwrap().stage.bone_meal_percent(),
                0.5
            );
            assert!(fertilize_to_giant(&mut loaded, hit));
        } else {
            assert!(loaded.grow_sapling(hit, 4));
        }
        assert_eq!(loaded.tree_stage(hit), Some(stage));
        assert_eq!(loaded.tree_part(hit).unwrap().base, base);
    }
}

fn forest_world() -> World {
    World::new(PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Life, Richness::Lush, None),
        Some(153600),
    ))
}

#[test]
fn wild_stages_match_the_distant_forest_and_random_ticks_are_local_and_bounded() {
    // Sample the birch and poplar stands north of the grassland, and a rainforest.
    check_wild_stages((-411, 1446));
    check_wild_stages((-34, -5));
}

fn check_wild_stages(center: (i32, i32)) {
    use TreeStage::*;
    let mut w = forest_world();
    let mut roots = Vec::new();
    let mut counts = [0; 5];
    for dz in -4..=4 {
        for dx in -4..=4 {
            let key = (center.0 + dx, center.1 + dz);
            w.ensure_chunk(key.0, key.1);
            w.chunks.get_mut(&key).unwrap().mesh_revision = 1;
            let trees = w.terrain.distant_trees(key.0, key.1);
            for t in trees {
                let stage = w.tree_stage(t.base).unwrap();
                assert_eq!(stage, t.stage);
                counts[match stage {
                    Sapling => 0,
                    Young => 1,
                    Branching => 2,
                    Mature => 3,
                    Giant => 4,
                    Tall => unreachable!(),
                }] += 1;
                if stage.grows_naturally() {
                    assert!(w.tree_growth(t.base).unwrap().is_wild());
                    roots.push((t.base, stage));
                }
            }
        }
    }
    assert!(counts.into_iter().all(|n| n > 0), "{counts:?}");
    let player = PlayerState::new([0.; 3]);
    assert!(SurfaceSave::capture(&w, &[], &player, 0.).forest.is_empty());
    for tick in 0..3000 {
        w.random_tick(tick, (center.0 + 12, center.1));
    }
    assert!(roots
        .iter()
        .all(|&(base, stage)| w.tree_stage(base) == Some(stage)));
    let mut transitions = 0;
    for tick in 3000..6600 {
        w.random_tick(tick, center);
        let mut changes = 0;
        for (base, prev) in &mut roots {
            let stage = w.tree_stage(*base).unwrap();
            if stage != *prev {
                assert!(matches!(
                    (*prev, stage),
                    (Sapling, Young) | (Young, Branching) | (Branching, Mature)
                ));
                changes += 1;
                *prev = stage;
            }
        }
        assert!(changes <= 1);
        transitions += changes;
    }
    assert!(transitions > 10);
    let save = SurfaceSave::capture(&w, &[], &player, 0.);
    assert!(!save.forest.is_empty() && save.forest.len() <= roots.len());
    assert!(save.planted.is_empty() && save.growing.is_empty());
    let mut other = forest_world();
    serde_json::from_str::<SurfaceSave>(&serde_json::to_string(&save).unwrap())
        .unwrap()
        .restore_world(&mut other);
    // Include lateral roots, off-axis branches and leaves in neighboring chunks.
    for (&key, chunk) in &w.chunks {
        other.ensure_chunk(key.0, key.1);
        let loaded = &other.chunks[&key].data;
        if let Some(i) = loaded.iter().zip(&chunk.data).position(|(a, b)| a != b) {
            panic!(
                "forest changed on reload at {:?}: {} -> {}",
                (
                    key.0 * 16 + (i % 16) as i32,
                    i / 256,
                    key.1 * 16 + (i / 16 % 16) as i32
                ),
                chunk.data[i],
                loaded[i]
            );
        }
    }
    for (base, stage) in roots {
        let key = World::chunk_of(base.0, base.2).0;
        assert_eq!(other.tree_stage(base), Some(stage));
        let distant = other.terrain.distant_trees(key.0, key.1);
        assert!(distant.iter().any(|t| t.base == base && t.stage == stage));
    }
}

#[test]
fn blocked_plantings_do_not_starve_wild_random_ticks() {
    let mut w = forest_world();
    let base = (-414..=-408)
        .flat_map(|x| (1443..=1449).map(move |z| (x, z)))
        .flat_map(|(x, z)| w.terrain.distant_trees(x, z))
        .find(|t| t.stage == TreeStage::Sapling)
        .unwrap()
        .base;
    let key = World::chunk_of(base.0, base.2).0;
    w.ensure_chunk(key.0, key.1);
    w.chunks.get_mut(&key).unwrap().mesh_revision = 1;
    // More blocked trees than there are ticks between retries.
    for i in 0..25 {
        let x = key.0 * 16 + i % 5;
        let z = key.1 * 16 + i / 5;
        w.set_block(x, 199, z, block::DIRT, 0);
        w.set_block(x, 200, z, block::SAPLING, 0);
        w.set_block(x, 201, z, block::STONE, 0);
    }
    for tick in 0..799 {
        w.random_tick(tick, (0, 0));
    }
    assert_eq!(w.tree_stage(base), Some(TreeStage::Sapling));
    for tick in 799..10799 {
        w.random_tick(tick, key);
        if w.tree_stage(base) == Some(TreeStage::Young) {
            return;
        }
    }
    panic!("the wild sapling never got a turn");
}

#[test]
fn wild_cut_pays_sticks_and_leaves_and_never_respawns_on_a_chunk_seam() {
    let mut w = forest_world();
    let root = (-415..=-407)
        .flat_map(|x| (1451..=1459).map(move |z| (x, z)))
        .flat_map(|(x, z)| w.terrain.distant_trees(x, z))
        .find(|t| t.stage == TreeStage::Young && (t.x.rem_euclid(16) < 3 || t.z.rem_euclid(16) < 3))
        .unwrap();
    let (x, y, z) = root.base;
    let k = World::chunk_of(x, z).0;
    w.ensure_chunk(k.0, k.1);
    let cut = w.fell_tree(root.base, 3).unwrap();
    assert!(
        matches!(cut.loot.as_slice(), [(item::STICK, 1..), (id, 1..)] if is_leaves_block(*id as u8))
    );
    w.evict_far_chunks(0, 0, 0);
    w.ensure_chunk(k.0, k.1);
    w.chunks.get_mut(&k).unwrap().mesh_revision = 1;
    for tick in 0..3000 {
        w.random_tick(tick, k);
    }
    assert_eq!(w.get_block_raw(x, y, z), block::AIR);
    assert!(w.tree_stage(root.base).is_none());
}
