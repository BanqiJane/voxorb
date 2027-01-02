use super::*;
use crate::blocks::ItemStack;
use crate::galaxy::Galaxy;
use crate::planets::PlanetTerrain;
use crate::player::{MoveInput, HALF_W};
use crate::terrain_common::CHUNK_VOLUME;
use std::collections::HashSet;

fn home() -> World {
    let galaxy = Galaxy::new(12345);
    let body = galaxy.home_system().find_body("p2").unwrap();
    World::new(PlanetTerrain::new(
        body.seed,
        body.config,
        Some(body.size_blocks),
    ))
}

fn meadow() -> World {
    let mut world = home();
    world.terrain.has_aquatic_life = false;
    let mut data = vec![block::AIR; CHUNK_VOLUME];
    data[100 * 256..101 * 256].fill(block::GRASS);
    world.insert_generated_chunk((0, 0), data);
    world
}

#[test]
fn lethal_lava_damage_reports_the_victim_before_removal_only_once() {
    let mut world = meadow();
    let mut mobs = MobManager::new(7);
    let mut player = PlayerState::new([8.5, 101., 11.5]);
    world.set_block(8, 101, 8, block::LAVA, 0);
    let id = mobs.spawn_mob(MobKind::Chicken, 8.5, 101., 8.5);
    mobs.mobs[0].lava_timer = 0.48;
    mobs.spawn_mob(MobKind::Sheep, 9.5, 101., 8.5);
    let mut hits = Vec::new();
    for _ in 0..2 {
        mobs.update_with_damage(&world, &mut player, false, 0.05, |mob| {
            hits.push((mob.id, mob.kind, mob.hp));
        });
    }
    assert_eq!(hits, [(id, MobKind::Chicken, 0)]);
    assert_eq!(mobs.mobs[0].kind, MobKind::Sheep);
}

#[test]
fn hand_feeding_requires_the_right_food_reach_and_visibility() {
    let mut world = meadow();
    let mut mobs = MobManager::new(7);
    let mut player = PlayerState::new([8.5, 101., 11.5]);
    let eye = [8.5, 101.4, 11.5];
    let dir = [0., 0., -1.];
    mobs.spawn_mob(MobKind::Cow, 8.5, 101., 8.5);
    player.inventory.slots[0] = Some(ItemStack::new(block::WATER_GRASS.into(), 2, None));
    assert_eq!(
        mobs.try_feed(&world, &mut player, eye, dir),
        Some(FeedResult::WrongFood(block::TALL_GRASS))
    );
    assert_eq!(player.inventory.count_of(block::WATER_GRASS.into()), 2);
    player.inventory.slots[0] = Some(ItemStack::new(block::TALL_GRASS.into(), 2, None));
    world.set_block(8, 101, 10, block::TALL_GRASS, 0);
    world.set_block(8, 101, 9, block::STONE, 0);
    assert_eq!(mobs.try_feed(&world, &mut player, eye, dir), None);
    world.set_block(8, 101, 9, block::AIR, 0);
    assert_eq!(
        mobs.try_feed(&world, &mut player, [8.5, 101.4, 15.], dir),
        None
    );
    player.set_mode(GameMode::Spectator);
    assert_eq!(mobs.try_feed(&world, &mut player, eye, dir), None);
    player.set_mode(GameMode::Creative);
    assert_eq!(
        mobs.try_feed(&world, &mut player, eye, dir),
        Some(FeedResult::Fed)
    );
    assert_eq!(player.inventory.count_of(block::TALL_GRASS.into()), 2);
    player.set_mode(GameMode::Survival);
    assert_eq!(
        mobs.try_feed(&world, &mut player, eye, dir),
        Some(FeedResult::Cooldown(60))
    );
    assert_eq!(player.inventory.count_of(block::TALL_GRASS.into()), 2);
    mobs.mobs[0].breeding.tick(31.);
    assert_eq!(mobs.mobs[0].breeding.ready, 0.);
    assert_eq!(
        mobs.try_feed(&world, &mut player, eye, dir),
        Some(FeedResult::Cooldown(29))
    );
    assert_eq!(player.inventory.count_of(block::TALL_GRASS.into()), 2);
    mobs.mobs[0].breeding.tick(29.);
    assert_eq!(
        mobs.try_feed(&world, &mut player, eye, dir),
        Some(FeedResult::Fed)
    );
    assert_eq!(player.inventory.count_of(block::TALL_GRASS.into()), 1);
    mobs.spawn_mob(MobKind::Zombie, 8.5, 101., 9.5);
    assert_eq!(mobs.try_feed(&world, &mut player, eye, dir), None);
    assert_eq!(player.inventory.count_of(block::TALL_GRASS.into()), 1);
    assert_eq!(world.get_block(8, 100, 8), block::GRASS);
}

fn animal_kinds() -> impl Iterator<Item = MobKind> {
    PASSIVE_KINDS
        .into_iter()
        .chain(FishSpecies::ALL.map(MobKind::Fish))
        .chain([
            MobKind::Squid,
            MobKind::SeaTurtle,
            MobKind::Dolphin,
            MobKind::Whale,
            MobKind::Frog,
        ])
}

fn meadow_and_pond() -> World {
    let mut world = meadow();
    let mut pond = vec![block::AIR; CHUNK_VOLUME];
    pond[90 * 256..100 * 256].fill(block::WATER);
    world.insert_generated_chunk((1, 0), pond);
    world
}

fn fixed_population() -> MobManager {
    MobManager {
        spawn_passive: false,
        ..Default::default()
    }
}

#[test]
fn sprint_pushes_animals_without_crossing_them_or_a_wall() {
    let mut world = meadow();
    for y in 101..=102 {
        world.set_block(8, y, 4, block::STONE, 0);
    }
    let input = MoveInput {
        forward: 1.,
        sprint: true,
        ..Default::default()
    };
    for (kind, young) in [(MobKind::Cow, false), (MobKind::Chicken, true)] {
        let mut player = PlayerState::new([8.5, 101., 11.5]);
        let mut mobs = fixed_population();
        mobs.spawn_mob(kind, 8.5, 101., 8.5);
        let m = &mut mobs.mobs[0];
        m.yaw = std::f32::consts::FRAC_PI_2;
        m.ai_timer = 5.;
        if young {
            m.make_juvenile(0.);
        }
        let r = m.spec().width * 0.5;
        for _ in 0..20 {
            player.step_physics_with_mobs(&world, input, 0.1, &mut mobs.mobs);
            mobs.update(&world, &mut player, false, 0.1);
            let m = &mobs.mobs[0];
            assert!(player.z - m.z >= r + HALF_W - 0.001);
            assert!(m.z >= 5. + r - 0.001);
            assert_eq!(m.hp, m.spec().hp);
        }
        assert!(mobs.mobs[0].z < 5. + r + 0.05);
        let z = mobs.mobs[0].z;
        player.set_mode(GameMode::Spectator);
        player.step_physics_with_mobs(&world, input, 0.1, &mut mobs.mobs);
        player.step_physics_with_mobs(&world, input, 0.1, &mut mobs.mobs);
        assert!(player.z < z);
        assert_eq!(mobs.mobs[0].z, z);
    }
}

#[test]
fn landing_on_an_animal_and_walking_into_a_stationary_player() {
    let world = meadow();
    let mut mobs = fixed_population();
    mobs.spawn_mob(MobKind::Pig, 8., 101., 8.);
    let mut p = PlayerState::new([8., 103., 8.]);
    p.vy = -15.;
    p.step_physics_with_mobs(&world, MoveInput::default(), 0.1, &mut mobs.mobs);
    assert!(p.on_ground);
    assert_eq!(p.y, 101. + mobs.mobs[0].spec().height);
    p = PlayerState::new([8., 101., 6.]);
    mobs.mobs[0].ai_walking = true;
    mobs.mobs[0].yaw = 0.;
    for _ in 0..14 {
        mobs.update(&world, &mut p, false, 0.1);
        assert!(mobs.mobs[0].z - p.z >= 0.999);
    }
    assert!((mobs.mobs[0].z - 7.).abs() < 0.01);
}

#[test]
fn pushing_a_swimmer_stops_at_the_bank() {
    let world = meadow_and_pond();
    let mut fish = Mob::new(1, MobKind::Fish(FishSpecies::Carp), 30., 94., 8., 0.);
    let mut p = PlayerState::new([28., 94., 8.]);
    let input = MoveInput {
        strafe: 1.,
        ..Default::default()
    };
    for _ in 0..20 {
        p.step_physics_with_mobs(&world, input, 0.1, std::slice::from_mut(&mut fish));
        assert!(p.x + HALF_W <= fish.x);
        assert!(aquatic::fits(&world, &fish.spec(), fish.x, fish.y, fish.z));
    }
    assert!(fish.x > 31.);
}

#[test]
fn patrol_avoids_low_branches_and_still_climbs_clear_ground() {
    use crate::trees::{TreeKind, TreePart};
    for obstacle in [block::LOG, block::LEAVES, block::STONE, block::DIRT] {
        let mut world = meadow();
        world.set_block(8, 101, 7, obstacle, 0);
        if obstacle == block::LOG {
            world.chunks.get_mut(&(0, 0)).unwrap().trees.insert(
                (101 * 256 + 7 * 16 + 8) as u16,
                TreePart {
                    base: (7, 101, 7),
                    kind: TreeKind::Branch {
                        step: [1, 0, 0],
                        diameter: 4,
                    },
                },
            );
        }
        if obstacle == block::STONE {
            world.set_block(8, 103, 7, block::LOG, 0);
        }
        let mut m = Mob::new(1, MobKind::Cow, 8.5, 101., 9., 0.);
        m.on_ground = true;
        m.ai_walking = true;
        let mut p = PlayerState::new([4., 101., 5.]);
        for _ in 0..12 {
            update_land(&mut m, &world, &mut p, false, 0.1, 0.6, 0.75);
            if obstacle != block::DIRT {
                assert_eq!(m.y, 101.);
            }
        }
        if obstacle == block::DIRT {
            assert!(m.y >= 102. && m.z < 8.);
        } else {
            assert!((m.x - 8.5).abs() > 0.6, "{obstacle} {m:?}");
        }
    }
}

fn feed(
    mobs: &mut MobManager,
    world: &World,
    p: &mut PlayerState,
    index: usize,
) -> Option<FeedResult> {
    let m = &mobs.mobs[index];
    let eye = [m.x, m.y + m.spec().height + 0.25, m.z];
    mobs.try_feed(world, p, eye, [0., -1., 0.])
}

#[test]
fn old_saves_recover_satiety_from_the_remaining_mate_search() {
    let old: Breeding = serde_json::from_str(r#"{"ready":17.5,"cooldown":0.0}"#).unwrap();
    let mut restored = old.restored();
    assert_eq!(restored.cooldown, 47.5);
    restored.tick(17.5);
    assert_eq!(restored.ready, 0.);
    assert_eq!(restored.cooldown, 30.);
}

#[test]
fn satiety_survives_damage_and_reload() {
    let world = meadow();
    let mut mobs = MobManager::default();
    let mut player = PlayerState::new([8., 101., 10.]);
    player.inventory.add(block::TALL_GRASS.into(), 3, None);
    mobs.spawn_mob(MobKind::Cow, 8.5, 101., 8.5);
    assert_eq!(
        feed(&mut mobs, &world, &mut player, 0),
        Some(FeedResult::Fed)
    );
    mobs.mobs[0].breeding.tick(12.5);
    mobs.mobs[0].hurt(1, 8., 10.);
    let saved = serde_json::to_string(&mobs.kept_animals()).unwrap();
    let mut loaded = MobManager::default();
    loaded.restore_animals(&serde_json::from_str::<Vec<KeptAnimal>>(&saved).unwrap());
    assert_eq!(loaded.mobs[0].breeding.ready, 17.5);
    assert_eq!(
        feed(&mut loaded, &world, &mut player, 0),
        Some(FeedResult::Cooldown(48))
    );
    assert_eq!(loaded.mobs[0].bite_progress(), 1.);
    assert_eq!(player.inventory.count_of(block::TALL_GRASS.into()), 2);
    loaded.mobs[0].breeding.tick(47.5);
    assert_eq!(
        feed(&mut loaded, &world, &mut player, 0),
        Some(FeedResult::Fed)
    );
}

#[test]
fn a_bucket_cancels_mate_search_but_keeps_the_fish_full() {
    let world = meadow_and_pond();
    let mut mobs = MobManager::default();
    let mut player = PlayerState::new([24., 94., 10.]);
    player.inventory.add(block::WATER_GRASS.into(), 2, None);
    let pos = (24, 94, 8);
    assert!(mobs.release_fish(&world, FishSpecies::Cod, pos));
    assert_eq!(
        feed(&mut mobs, &world, &mut player, 0),
        Some(FeedResult::Fed)
    );
    let bucket = mobs
        .catch_fish_bucket(&world, [24.5, 96., 8.5], [0., -1., 0.])
        .unwrap();
    assert!(mobs.release_fish_bucket(&world, &bucket, pos));
    assert_eq!(mobs.mobs[0].breeding.ready, 0.);
    assert_eq!(
        feed(&mut mobs, &world, &mut player, 0),
        Some(FeedResult::Cooldown(60))
    );
    assert_eq!(player.inventory.count_of(block::WATER_GRASS.into()), 1);
}

#[test]
fn breeding_each_species_requires_two_meals_and_cools_both_parents() {
    let world = meadow_and_pond();
    for kind in animal_kinds() {
        let mut mobs = fixed_population();
        let (x, y) = if kind.is_aquatic() {
            (24., 94.)
        } else {
            (8., 101.)
        };
        let mut player = PlayerState::new([x, y + 1., 10.]);
        let food = u16::from(kind.food().unwrap());
        player.inventory.add(food, 4, None);
        let d = (mob_spec(kind).width + 0.2).max(1.6);
        for offset in [-0.5, 0.5] {
            mobs.spawn_mob(kind, x + offset * d, y, 8.);
        }
        assert_eq!(
            feed(&mut mobs, &world, &mut player, 0),
            Some(FeedResult::Fed)
        );
        mobs.update(&world, &mut player, false, 0.05);
        assert!(!mobs.mobs[0].breeding.paired());
        assert_eq!(
            feed(&mut mobs, &world, &mut player, 1),
            Some(FeedResult::Fed),
            "{kind:?}"
        );
        for _ in 0..25 {
            mobs.update(&world, &mut player, false, 0.1);
            assert_eq!(mobs.mobs.len(), 2);
            assert!(mobs.mobs.iter().all(|m| m.breeding.paired()), "{kind:?}");
        }
        for _ in 0..10 {
            mobs.update(&world, &mut player, false, 0.1);
            if mobs.newborn.is_some() {
                break;
            }
        }
        assert_eq!(mobs.mobs.len(), 3, "{kind:?}");
        let child = &mobs.mobs[2];
        assert_eq!(child.kind, kind.stage_spec(true).kind);
        assert_eq!(child.juvenile_age, Some(0.));
        assert!(child.kept && child.breeding == Breeding::default());
        if kind.is_aquatic() {
            assert!(aquatic::fits(
                &world,
                &child.spec(),
                child.x,
                child.y,
                child.z
            ));
        } else {
            assert_eq!(child.y, 101.);
        }
        for i in 0..2 {
            assert_eq!(
                feed(&mut mobs, &world, &mut player, i),
                Some(FeedResult::Cooldown(300)),
                "{kind:?}"
            );
        }
        assert_eq!(player.inventory.count_of(food), 2);
        mobs.update(&world, &mut player, false, 0.1);
        assert!(mobs.newborn.is_none());
        assert!(mobs.mobs[..2]
            .iter()
            .all(|m| m.breeding.cooldown < 300. && m.breeding.cooldown > 299.));
        player.x += 100.;
        for _ in 0..3001 {
            mobs.update(&world, &mut player, false, 0.1);
        }
        assert_eq!(mobs.mobs.len(), 3);
        assert!(mobs.mobs.iter().all(|m| m.breeding == Breeding::default()));
    }
}

#[test]
fn breeding_rechecks_distance_walls_and_pair_identity() {
    let mut world = meadow();
    let mut player = PlayerState::new([8., 101., 10.]);
    let mut mobs = fixed_population();
    for (kind, x) in [
        (MobKind::Pig, 3.5),
        (MobKind::Cow, 8.5),
        (MobKind::Pig, 12.5),
    ] {
        mobs.spawn_mob(kind, x, 101., 8.5);
        mobs.mobs.last_mut().unwrap().breeding.start();
    }
    mobs.update(&world, &mut player, false, 0.1);
    assert!(mobs.mobs.iter().all(|m| !m.breeding.paired()));
    mobs.mobs[2].x = 10.5;
    world.set_block(8, 101, 8, block::STONE, 0);
    mobs.update(&world, &mut player, false, 0.1);
    assert!(mobs.mobs.iter().all(|m| !m.breeding.paired()));
    world.set_block(8, 101, 8, block::AIR, 0);
    mobs.update(&world, &mut player, false, 0.1);
    assert!(mobs.mobs[0].breeding.paired() && mobs.mobs[2].breeding.paired());
    let mut expected = mobs.mobs[2].breeding;
    mobs.mobs[2].hurt(1, 8., 8.);
    mobs.update(&world, &mut player, false, 0.1);
    expected.tick(0.1);
    assert_eq!(mobs.mobs[2].breeding, expected);
    assert!(mobs.mobs[0].breeding.paired());
    mobs.mobs[2].hp = 0;
    mobs.update(&world, &mut player, false, 0.1);
    assert!(!mobs.mobs[0].breeding.paired());
    for _ in 0..310 {
        mobs.update(&world, &mut player, false, 0.1);
    }
    assert!(mobs
        .mobs
        .iter()
        .all(|m| m.breeding.ready == 0. && m.breeding.cooldown > 28.));
    for _ in 0..290 {
        mobs.update(&world, &mut player, false, 0.1);
    }
    assert!(mobs
        .mobs
        .iter()
        .all(|m| m.breeding == Breeding::default() && !m.is_juvenile()));
}

#[test]
fn distant_mates_approach_before_courtship_on_land_and_in_water() {
    let world = meadow_and_pond();
    for (kind, x, y) in [
        (MobKind::Sheep, 8., 101.),
        (MobKind::Fish(FishSpecies::Carp), 24., 94.),
        (MobKind::Frog, 24., 99.7),
    ] {
        let mut mobs = fixed_population();
        let mut player = PlayerState::new([x, y, 13.]);
        for dx in [-3.8, 3.8] {
            mobs.spawn_mob(kind, x + dx, y, 8.);
            let m = mobs.mobs.last_mut().unwrap();
            m.kept = true;
            m.breeding.start();
        }
        for step in 0..120 {
            mobs.update(&world, &mut player, false, 0.1);
            if step < 32 {
                assert_eq!(mobs.mobs.len(), 2);
                assert!(mobs.mobs.iter().all(|m| m.breeding.paired()), "{kind:?}");
            }
            if mobs.newborn.is_some() {
                break;
            }
        }
        assert_eq!(mobs.mobs.len(), 3, "{kind:?}");
        assert!(mobs.mobs[1].x - mobs.mobs[0].x < 3.);
    }
}

#[test]
fn knockback_at_the_search_boundary_keeps_the_same_pair_and_clock() {
    let world = meadow();
    let mut mobs = fixed_population();
    let mut player = PlayerState::new([8., 101., 12.]);
    for x in [4., 12.] {
        mobs.spawn_mob(MobKind::Pig, x, 101., 8.);
        mobs.mobs.last_mut().unwrap().breeding.start();
    }
    mobs.update(&world, &mut player, false, 0.1);
    assert!(mobs.mobs[0].breeding.paired());
    assert!(mobs.mobs[0].hurt(1, 5., 8.));
    for step in 1..=20 {
        mobs.update(&world, &mut player, false, 0.1);
        for m in &mobs.mobs {
            assert!(m.breeding.paired());
            assert!((m.breeding.ready - (29.9 - step as f32 * 0.1)).abs() < 0.001);
        }
    }
    assert!(mobs.mobs[1].x - mobs.mobs[0].x < 8.);
}

#[test]
fn a_hit_does_not_restart_courtship() {
    let world = meadow();
    let mut mobs = fixed_population();
    let mut player = PlayerState::new([8., 101., 12.]);
    for x in [7., 9.] {
        mobs.spawn_mob(MobKind::Cow, x, 101., 8.);
        mobs.mobs.last_mut().unwrap().breeding.start();
    }
    for _ in 0..22 {
        mobs.update(&world, &mut player, false, 0.1);
    }
    let state = mobs.mobs[0].breeding;
    assert!(mobs.mobs[0].hurt(1, 7., 9.));
    assert_eq!(mobs.mobs[0].breeding, state);
    for _ in 0..16 {
        mobs.update(&world, &mut player, false, 0.1);
    }
    assert_eq!(mobs.mobs.len(), 3);
}

#[test]
fn breeding_waits_for_water_and_preserves_fish_cooldown_through_buckets() {
    let mut world = meadow();
    let mut mobs = fixed_population();
    let mut player = PlayerState::new([8., 102., 10.]);
    player.inventory.add(block::WATER_GRASS.into(), 4, None);
    for x in [7, 8] {
        world.set_block(x, 101, 8, block::WATER, 0);
        assert!(mobs.release_fish(&world, FishSpecies::Cod, (x, 101, 8)));
        assert_eq!(
            feed(&mut mobs, &world, &mut player, (x - 7) as usize),
            Some(FeedResult::Fed)
        );
    }
    for _ in 0..36 {
        mobs.update(&world, &mut player, false, 0.1);
    }
    assert_eq!(mobs.mobs.len(), 2);
    assert!(mobs
        .mobs
        .iter()
        .all(|m| m.breeding.needs_space() && (56.0..57.0).contains(&m.breeding.cooldown)));
    for x in [7, 8] {
        world.set_block(x, 101, 9, block::WATER, 0);
    }
    for _ in 0..6 {
        mobs.update(&world, &mut player, false, 0.1);
    }
    assert_eq!(mobs.kept_fish().len(), 3);
    assert!(mobs.kept_animals().is_empty());
    let bucket = mobs
        .catch_fish_bucket(&world, [7.5, 103., 8.5], [0., -1., 0.])
        .unwrap();
    assert!(mobs.release_fish_bucket(&world, &bucket, (7, 101, 8)));
    assert!(matches!(
        feed(&mut mobs, &world, &mut player, 2),
        Some(FeedResult::Cooldown(_))
    ));
}

#[test]
fn feeding_can_mature_every_species_and_a_miss_preserves_age() {
    let mut world = meadow_and_pond();
    world.set_block(24, 95, 8, block::WATER_GRASS, 0);
    let mut player = PlayerState::new([8., 101., 8.]);
    player.set_mode(GameMode::Creative);
    for kind in animal_kinds() {
        let mut mobs = MobManager::new(7);
        let (x, y, food) = if kind.is_aquatic() {
            (24.5, 94., block::WATER_GRASS)
        } else {
            (8.5, 101., block::TALL_GRASS)
        };
        let id = mobs.spawn_mob(kind, x, y, 8.5);
        mobs.mobs[0].make_juvenile(12.);
        player.inventory.slots[0] = Some(ItemStack::new(food.into(), 1, None));
        let mut grew = false;
        for attempt in 0..200 {
            let result = mobs.try_feed(&world, &mut player, [x, y + 3., 8.5], [0., -1., 0.]);
            if result == Some(FeedResult::Grew) {
                assert!(attempt > 0);
                grew = true;
                break;
            }
            assert_eq!(result, Some(FeedResult::Fed), "{kind:?}");
            assert_eq!(mobs.mobs[0].juvenile_age, Some(12.));
        }
        let m = &mobs.mobs[0];
        assert!(grew && !m.is_juvenile(), "{kind:?}");
        assert_eq!(m.breeding, Breeding::default());
        assert_eq!((m.kind, m.id, m.hp), (kind, id, mob_spec(kind).hp));
    }
}

#[test]
fn grazing_only_changes_the_grass_under_an_idle_land_animal_and_can_mature_it() {
    let mut world = meadow();
    let mut mobs = MobManager::new(56);
    let player = PlayerState::new([8., 101., 8.]);
    mobs.spawn_mob(MobKind::Sheep, 8.5, 101., 8.5);
    mobs.mobs[0].on_ground = true;
    let (mut eaten, mut grown) = (0, 0);
    for i in 0..4000 {
        let grass = if i % 2 == 0 {
            block::GRASS
        } else {
            block::SAVANNA_GRASS
        };
        world.set_block(8, 100, 8, grass, 0);
        mobs.mobs[0].make_juvenile(0.);
        mobs.mobs[0].eating_timer = 0.;
        mobs.graze(&mut world, &player);
        let m = &mobs.mobs[0];
        if world.get_block(8, 100, 8) == block::DIRT {
            eaten += 1;
            grown += usize::from(!m.is_juvenile());
            assert!(m.eating_timer > 0.);
        } else {
            assert_eq!(world.get_block(8, 100, 8), grass);
            assert!(m.is_juvenile());
        }
    }
    assert!((320..480).contains(&eaten), "{eaten} bites");
    assert!((5..40).contains(&grown), "{grown} grew up");
    assert_eq!(world.get_block(8, 100, 9), block::GRASS);
    assert!(world.take_detached().is_empty());
}

#[test]
fn swimming_fleeing_walking_airborne_or_hostile_mobs_cannot_strip_grass() {
    let mut world = meadow();
    let mut mobs = MobManager::new(8);
    let player = PlayerState::new([8., 101., 8.]);
    for (i, kind) in [
        MobKind::Frog,
        MobKind::Zombie,
        MobKind::Cow,
        MobKind::Pig,
        MobKind::Duck,
        MobKind::Goose,
    ]
    .into_iter()
    .enumerate()
    {
        mobs.spawn_mob(kind, i as f32 + 0.5, 101., 8.5);
        mobs.mobs[i].on_ground = true;
    }
    mobs.mobs[2].flee_timer = 1.;
    mobs.mobs[3].ai_walking = true;
    mobs.mobs[4].on_ground = false;
    world.set_block(5, 100, 8, block::FARMLAND, 0);
    for _ in 0..100 {
        mobs.graze(&mut world, &player);
    }
    for x in 0..5 {
        assert_eq!(world.get_block(x, 100, 8), block::GRASS);
    }
    assert_eq!(world.get_block(5, 100, 8), block::FARMLAND);
}

#[test]
fn land_animals_usually_spawn_alone_and_sometimes_as_either_pair() {
    let world = meadow();
    let mut mobs = MobManager::new(13);
    let mut mixed = 0;
    let mut adults = 0;
    let mut young = HashSet::new();
    for _ in 0..4000 {
        mobs.mobs.clear();
        let count = mobs.spawn_land_animals(&world, (8, 101, 8), true, 2);
        assert_eq!(mobs.mobs.len(), count);
        let leader = &mobs.mobs[0];
        assert!(!leader.is_juvenile());
        if count == 2 {
            let partner = &mobs.mobs[1];
            assert_eq!(leader.kind, partner.kind);
            assert!((1.0..=2.).contains(&(leader.x - partner.x).hypot(leader.z - partner.z)));
            if partner.is_juvenile() {
                mixed += 1;
                young.insert(partner.kind);
            } else {
                adults += 1;
            }
        }
    }
    assert!((140..260).contains(&mixed), "{mixed} mixed pairs");
    assert!((140..260).contains(&adults), "{adults} adult pairs");
    assert_eq!(young, PASSIVE_KINDS.into_iter().collect());
}

#[test]
fn partners_need_both_a_free_slot_and_suitable_ground() {
    let mut world = meadow();
    let mut mobs = MobManager::new(14);
    for _ in 0..100 {
        mobs.mobs.clear();
        assert_eq!(mobs.spawn_land_animals(&world, (8, 101, 8), true, 1), 1);
        assert_eq!(mobs.mobs.len(), 1);
    }
    for x in 6..=10 {
        for z in 6..=10 {
            if (x, z) != (8, 8) {
                world.set_block(x, 100, z, block::WATER, 0);
            }
        }
    }
    for _ in 0..100 {
        mobs.mobs.clear();
        assert_eq!(mobs.spawn_land_animals(&world, (8, 101, 8), true, 2), 1);
    }
}

#[test]
fn initial_and_periodic_spawns_both_include_young_and_obey_caps() {
    let mut world = meadow();
    let mut player = PlayerState::new([8., 101., -16.]);
    let density = 0.5;
    world.terrain.config.fauna_density = density;
    for initial in [true, false] {
        let mut saw_young = false;
        for seed in 1..=128 {
            let mut mobs = MobManager::new(seed);
            if initial {
                mobs.initial_spawn(&world, player.x, player.z);
                assert!(mobs.mobs.len() <= initial_passive_count(density));
            } else {
                for _ in 0..15 {
                    mobs.spawn_timer = 0.;
                    mobs.update(&world, &mut player, false, 0.);
                }
                assert!(mobs.mobs.len() <= passive_cap(density));
            }
            saw_young |= mobs.mobs.iter().any(Mob::is_juvenile);
        }
        assert!(saw_young, "initial={initial}");
    }
}

#[test]
fn aquatic_pairs_use_the_same_species_and_share_the_population_budget() {
    let mut world = home();
    let mut found = HashSet::new();
    let mut adults = false;
    for (x, z) in [(-300, -724), (6536, -2680), (608, 672)] {
        let ((cx, cz), _, _) = World::chunk_of(x, z);
        for i in cx - 1..=cx + 1 {
            for j in cz - 1..=cz + 1 {
                world.ensure_chunk(i, j);
            }
        }
        let mut mobs = MobManager::new(53);
        for _ in 0..600 {
            mobs.mobs.clear();
            mobs.spawn_aquatic(&world, x as f32, 100., z as f32, 1);
            let [leader, other] = mobs.mobs.as_slice() else {
                continue;
            };
            if leader.kind == MobKind::Tadpole {
                continue;
            }
            assert!(!leader.is_juvenile());
            if other.is_juvenile() {
                assert_eq!(other.kind, leader.kind.stage_spec(true).kind);
                found.insert(leader.kind);
            } else if !matches!(leader.kind, MobKind::Fish(_)) {
                assert_eq!(other.kind, leader.kind);
                adults = true;
            }
            assert!((leader.x - other.x).hypot(leader.z - other.z) >= leader.spec().width);
        }
    }
    assert!(adults);
    assert!(found.iter().any(|m| matches!(m, MobKind::Fish(_))));
    for kind in [
        MobKind::Dolphin,
        MobKind::SeaTurtle,
        MobKind::Squid,
        MobKind::Whale,
        MobKind::Frog,
    ] {
        assert!(found.contains(&kind), "missing juvenile of {kind:?}");
    }
    world.terrain.config.fauna_density = 1. / 27.;
    let mut mobs = MobManager::new(31);
    mobs.spawn_aquatic(&world, -300., 100., -724., 8);
    assert_eq!(mobs.mobs.len(), 1);
    assert!(!mobs.mobs[0].is_juvenile());
}

#[test]
fn every_animal_matures_in_place_and_zombies_do_not_have_young() {
    let world = meadow_and_pond();
    let mut player = PlayerState::new([8., 101., 8.]);
    let mut mobs = MobManager::new(7);
    mobs.spawn_passive = false;
    for kind in animal_kinds() {
        let adult = mob_spec(kind);
        let (x, y) = if kind.is_aquatic() {
            (24.5, 94.)
        } else {
            (8.5, 101.)
        };
        let id = mobs.spawn_mob(kind, x, y, 8.5);
        let m = &mut mobs.mobs[0];
        m.make_juvenile(JUVENILE_GROWTH_SECONDS - 0.15);
        assert!(m.spec().width < adult.width && m.spec().height < adult.height);
        assert!(m.hp < adult.hp);
        m.egg_timer = 1.;
        assert_eq!(m.tick_egg(1., 0.), None);
        mobs.update(&world, &mut player, false, 0.1);
        assert!(mobs.mobs[0].is_juvenile());
        assert_eq!(mobs.mobs[0].egg_timer, 1.);
        mobs.update(&world, &mut player, false, 0.1);
        let m = mobs.mobs.pop().unwrap();
        assert!(!m.is_juvenile());
        assert_eq!((m.id, m.kind, m.hp), (id, kind, adult.hp));
    }
    let mut zombie = Mob::new(0, MobKind::Zombie, 8.5, 101., 8.5, 0.);
    zombie.make_juvenile(0.);
    assert!(!zombie.is_juvenile());
}

#[test]
fn lambs_have_smaller_hitboxes_and_need_clearance_before_shearing() {
    let mut world = meadow();
    let mut player = PlayerState::new([8., 101., 8.]);
    let mut mobs = MobManager::default();
    mobs.spawn_mob(MobKind::Sheep, 8.5, 101., 8.5);
    mobs.mobs[0].make_juvenile(JUVENILE_GROWTH_SECONDS - 0.05);
    let dir = [0., 0., -1.];
    let eye = [8.5, 101.45, 10.];
    let high = [8.5, 101.9, 10.];
    assert_eq!(mobs.raycast(eye, dir, 4.), Some(0));
    assert_eq!(mobs.raycast(high, dir, 4.), None);
    assert!(mobs.shear(&world, eye, dir, 0., 10.).is_none());
    world.set_block(8, 102, 8, block::STONE, 0);
    mobs.update(&world, &mut player, false, 0.1);
    assert!(mobs.mobs[0].is_juvenile());
    world.set_block(8, 102, 8, block::AIR, 0);
    mobs.update(&world, &mut player, false, 0.1);
    assert_eq!(mobs.raycast(high, dir, 4.), Some(0));
    assert!(mobs.shear(&world, eye, dir, 0., 10.).is_some());
}

#[test]
fn bucket_and_pond_preserve_the_age_of_a_young_fish() {
    use crate::voyage::{Settings, TravelerSave};
    let mut world = meadow();
    let pos = (8, 101, 8);
    world.set_block(8, 101, 8, block::WATER, 0);
    let mut player = PlayerState::new([8., 102., 8.]);
    let mut mobs = MobManager::default();
    mobs.spawn_mob(MobKind::Fish(FishSpecies::Cod), 8.5, 101.2, 8.5);
    mobs.mobs[0].make_juvenile(JUVENILE_GROWTH_SECONDS - 0.15);
    let bucket = mobs
        .catch_fish_bucket(&world, [8.5, 103., 8.5], [0., -1., 0.])
        .unwrap();
    assert_eq!(bucket.id, FishSpecies::Cod.bucket());
    player.inventory.add_stack(&bucket);
    player.inventory.quick_move(0);
    let save = TravelerSave::capture(&player, &Settings::default(), std::iter::empty());
    player.inventory.clear();
    save.restore(&mut player);
    let restored = player.inventory.slots.iter().flatten().next().unwrap();
    assert_eq!(restored, &bucket);
    assert!(mobs.release_fish_bucket(&world, restored, pos));
    let saved = serde_json::to_string(&mobs.kept_fish()).unwrap();
    mobs.mobs.clear();
    mobs.restore_fish(&serde_json::from_str::<Vec<_>>(&saved).unwrap());
    mobs.update(&world, &mut player, false, 0.1);
    assert!(mobs.mobs[0].is_juvenile());
    mobs.mobs[0].x = 8.28;
    mobs.update(&world, &mut player, false, 0.1);
    assert!(!mobs.mobs[0].is_juvenile());
    assert!((8.44..=8.56).contains(&mobs.mobs[0].x));
}
