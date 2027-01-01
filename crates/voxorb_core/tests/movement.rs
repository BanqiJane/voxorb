use voxorb_core::{
    block_ids::block,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    player::{GameMode, MoveInput, PlayerState, Stance, HALF_W, SPRINT_SPEED, WALK_SPEED},
    voyage::SurfaceSave,
    world::World,
};

fn track() -> (World, PlayerState) {
    let mut world = World::new(PlanetTerrain::new(
        13,
        create_planet(PlanetType::Mineral, Richness::Normal, None),
        None,
    ));
    world.ensure_chunk(0, 0);
    for x in 0..16 {
        for z in 0..16 {
            world.set_block(x, 199, z, block::STONE, 0);
        }
    }
    let mut player = PlayerState::new([8.5, 200., 12.5]);
    player.on_ground = true;
    (world, player)
}

fn advance(world: &World, mut p: PlayerState, input: MoveInput, hz: u32) -> (PlayerState, f32) {
    let mut peak = p.y;
    for _ in 0..hz {
        p.step_physics(world, input, 1. / hz as f32);
        peak = peak.max(p.y);
    }
    (p, peak)
}

#[test]
fn leaving_spectator_restores_gravity_and_walking_without_starting_a_shuttle() {
    let (world, mut p) = track();
    p.set_mode(p.mode.next());
    p.set_mode(p.mode.next());
    assert_eq!(p.mode, GameMode::Spectator);
    p.step_physics(
        &world,
        MoveInput {
            forward: 1.,
            jump: true,
            ..Default::default()
        },
        0.1,
    );
    assert!(p.flying && p.vy > 0. && p.vz < 0.);
    let (height, z) = (p.y, p.z);
    p.set_mode(p.mode.next());
    assert_eq!(p.mode, GameMode::Survival);
    assert!(!p.flying && !p.auto_land && !p.in_shuttle());
    p.step_physics(&world, MoveInput::default(), 1. / 60.);
    assert!(p.y < height && p.vy < 0.);
    assert_eq!(p.z, z);
    let (mut p, _) = advance(&world, p, MoveInput::default(), 60);
    assert!(p.on_ground);
    p.step_physics(
        &world,
        MoveInput {
            forward: 1.,
            ..Default::default()
        },
        0.1,
    );
    assert!(p.on_ground && p.z < z && p.vz.abs() <= WALK_SPEED);
}

#[test]
fn creative_flight_is_distinct_from_a_deliberately_started_survival_shuttle() {
    let (_, mut p) = track();
    p.set_mode(GameMode::Creative);
    p.toggle_flight_or_shuttle();
    p.set_mode(GameMode::Survival);
    assert!(!p.flying);
    p.toggle_flight_or_shuttle();
    assert!(p.in_shuttle() && !p.auto_land);
    p.toggle_flight_or_shuttle();
    p.set_mode(GameMode::Survival);
    assert!(p.in_shuttle() && p.auto_land);
}

#[test]
fn sprint_requires_forward_motion_and_normalizes_diagonals() {
    let (world, p) = track();
    for (forward, strafe, sprint, speed) in [
        (1., 0., false, WALK_SPEED),
        (1., 0., true, SPRINT_SPEED),
        (1., 1., true, SPRINT_SPEED),
        (0., -1., true, WALK_SPEED),
    ] {
        let input = MoveInput {
            forward,
            strafe,
            sprint,
            auto_jump: true,
            ..Default::default()
        };
        let (end, peak) = advance(&world, p.clone(), input, 60);
        assert!((end.vx.hypot(end.vz) - speed).abs() < 0.01);
        assert_eq!(end.sprinting, sprint && forward > 0.);
        assert_eq!(peak, p.y);
    }
}

#[test]
fn snow_steps_preserve_headroom_and_free_feet_embedded_in_an_old_save() {
    let (mut world, p) = track();
    let walk = MoveInput {
        forward: 1.,
        ..Default::default()
    };
    for (z, meta) in [(11, 1), (10, 3), (9, 5), (8, 6)] {
        world.set_block(8, 200, z, block::SNOW_LAYER, meta);
    }
    world.set_block(8, 200, 7, block::SNOW, 0);
    let (end, peak) = advance(&world, p.clone(), walk, 60);
    assert!(end.z < 7. && peak == 201., "{end:?}");

    world.set_block(8, 202, 10, block::STONE, 0);
    let (end, peak) = advance(&world, p.clone(), walk, 60);
    assert!(end.z >= 11. + HALF_W && peak == 200.125);
    world.set_block(8, 200, 12, block::SNOW_LAYER, 5);
    let (end, _) = advance(&world, p, MoveInput::default(), 60);
    assert_eq!(end.y, 200.625);
    assert!(end.on_ground);
}

#[test]
fn auto_jump_uses_normal_jump_arc_and_checks_clearance() {
    let (mut world, p) = track();
    for z in 0..=8 {
        world.set_block(8, 200, z, block::STONE, 0);
    }
    let walk = MoveInput {
        forward: 1.,
        ..Default::default()
    };
    let auto = MoveInput {
        auto_jump: true,
        ..walk
    };
    for input in [
        walk,
        MoveInput {
            descend: true,
            ..auto
        },
    ] {
        let (end, peak) = advance(&world, p.clone(), input, 60);
        assert!(end.z >= 9.29);
        assert_eq!(peak, p.y);
    }
    for hz in [15, 60, 144] {
        for sprint in [false, true] {
            let (end, peak) = advance(&world, p.clone(), MoveInput { sprint, ..auto }, hz);
            assert!((201.1..201.3).contains(&peak), "{hz} Hz: peak {peak}");
            assert!(
                end.z < 9. && (201.0..201.05).contains(&end.y),
                "{hz} Hz: {end:?}"
            );
        }
    }
    // Reject a wall, a low ceiling over the step, and one over the takeoff.
    for (y, z) in [(201, 8), (202, 8), (202, 9)] {
        world.set_block(8, y, z, block::STONE, 0);
        let (_, peak) = advance(&world, p.clone(), auto, 60);
        assert_eq!(peak, p.y, "obstacle at y={y}, z={z}");
        world.set_block(8, y, z, block::AIR, 0);
    }
}

fn toggle_prone() -> MoveInput {
    MoveInput {
        toggle_prone: true,
        ..Default::default()
    }
}

#[test]
fn low_stances_slow_movement_and_lower_the_eye_without_moving_feet() {
    let (world, p) = track();
    let mut last_eye = p.eye_y();
    for stance in [Stance::Crouching, Stance::Prone] {
        let mut player = p.clone();
        if stance == Stance::Prone {
            player.step_physics(&world, toggle_prone(), 0.1);
            assert!(player.eye_y() < p.eye_y() && player.height() > stance.height());
        }
        let input = MoveInput {
            descend: stance == Stance::Crouching,
            jump: stance == Stance::Prone,
            sprint: true,
            auto_jump: true,
            forward: 1.,
            strafe: 1.,
            ..MoveInput::default()
        };
        let (mut end, peak) = advance(&world, player, input, 60);
        assert_eq!(end.stance, stance);
        assert_eq!(end.height(), stance.height());
        assert!(!end.sprinting);
        assert!((end.vx.hypot(end.vz) - stance.speed()).abs() < 0.01);
        assert_eq!((end.y, peak), (p.y, p.y));
        assert!(end.eye_y() < last_eye && end.eye_pos()[1] < end.y + end.height());
        last_eye = end.eye_y();
        assert!(end.block_intersects_player(end.x as i32, 200, end.z as i32));
        assert_eq!(
            end.block_intersects_player(end.x as i32, 201, end.z as i32),
            stance == Stance::Crouching
        );
        if stance == Stance::Prone {
            end.step_physics(&world, toggle_prone(), 0.1);
        }
        let (end, _) = advance(&world, end, MoveInput::default(), 60);
        assert_eq!(end.eye_y(), p.eye_y());
        assert_eq!(end.stance, Stance::Standing);
    }
}

#[test]
fn crawl_out_of_tunnel_via_half_slab_and_rise_only_when_clear() {
    let (mut world, p) = track();
    world.set_block(8, 201, 11, block::OAK_SLAB, 8);
    world.set_block(8, 201, 10, block::STONE, 0);
    world.set_block(8, 201, 9, block::OAK_SLAB, 8);
    let walk = MoveInput {
        forward: 1.,
        ..MoveInput::default()
    };
    for hz in [15, 60, 144] {
        let (standing, _) = advance(&world, p.clone(), walk, hz);
        assert!(standing.z >= 12. + HALF_W);
        let (mut low, _) = advance(
            &world,
            p.clone(),
            MoveInput {
                descend: true,
                ..walk
            },
            hz,
        );
        assert!((11. + HALF_W..11.4).contains(&low.z));
        low.step_physics(&world, MoveInput::default(), 0.1);
        assert_eq!(low.stance, Stance::Crouching);
        low.step_physics(&world, toggle_prone(), 0.1);
        let (mut low, _) = advance(&world, low, walk, hz);
        assert!(low.z < 11. && low.z > 9.7);
        low.step_physics(&world, toggle_prone(), 0.1);
        assert!(!low.wants_prone());
        assert_eq!(low.stance, Stance::Prone);
        let mut crossed_slab = false;
        for _ in 0..hz {
            if low.z >= 10. - HALF_W {
                assert_eq!(low.stance, Stance::Prone);
            }
            if low.stance == Stance::Crouching {
                crossed_slab = true;
            }
            low.step_physics(&world, walk, 1. / hz as f32);
        }
        assert!(crossed_slab);
        assert_eq!(low.stance, Stance::Standing);
        assert_eq!(low.eye_y(), p.eye_y());
    }
}

#[test]
fn shift_guards_edges_but_allows_jumping_and_flight_descent() {
    let (mut world, p) = track();
    for x in 0..16 {
        for z in 0..12 {
            world.set_block(x, 199, z, block::AIR, 0);
        }
    }
    let crouch = MoveInput {
        descend: true,
        forward: 1.,
        strafe: 1.,
        ..MoveInput::default()
    };
    let (mut low, _) = advance(&world, p, crouch, 60);
    assert!(low.on_ground && low.z >= 12. - HALF_W && low.x > 9.5);
    low.step_physics(
        &world,
        MoveInput {
            jump: true,
            ..crouch
        },
        0.05,
    );
    assert!(low.vy > 0.);
    low.set_mode(GameMode::Creative);
    low.toggle_flight_or_shuttle();
    low.step_physics(
        &world,
        MoveInput {
            descend: true,
            ..toggle_prone()
        },
        0.1,
    );
    assert_eq!(low.stance, Stance::Standing);
    assert!(low.vy < 0.);
}

#[test]
fn prone_survives_save_in_a_tunnel_and_resets_on_respawn() {
    let (mut world, mut p) = track();
    p.step_physics(&world, toggle_prone(), 0.1);
    let (p, _) = advance(&world, p, MoveInput::default(), 60);
    world.set_block(8, 201, 12, block::STONE, 0);
    let saved = SurfaceSave::capture(&world, &[], &p, 0.);
    let json = serde_json::to_string(&saved).unwrap();
    let saved: SurfaceSave = serde_json::from_str(&json).unwrap();
    let mut restored = PlayerState::new([3.5, 200., 5.5]);
    saved.restore_pose(&mut restored, 153600);
    assert_eq!(restored.eye_pos(), p.eye_pos());
    assert!(restored.wants_prone());
    restored.respawn();
    assert_eq!(restored.stance, Stance::Standing);
    assert!(!restored.wants_prone());
}

#[test]
fn a_shallow_pool_only_covers_the_eyes_when_prone() {
    let (mut world, mut p) = track();
    world.set_block(8, 200, 12, block::WATER, 0);
    let crouch = MoveInput {
        descend: true,
        ..Default::default()
    };
    p.step_physics(&world, crouch, 0.1);
    assert!(p.feet_in_water && !p.eye_in_water);
    p.step_physics(&world, toggle_prone(), 0.1);
    p.step_physics(&world, MoveInput::default(), 0.1);
    assert!(p.eye_in_water && p.air < p.air_max);
    p.step_physics(&world, toggle_prone(), 0.1);
    p.step_physics(&world, crouch, 0.1);
    assert_eq!(p.stance, Stance::Crouching);
    assert!(!p.eye_in_water && p.air == p.air_max);
}
