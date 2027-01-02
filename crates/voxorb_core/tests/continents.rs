use voxorb_core::{
    block_ids::{block, is_ore_block, is_water},
    blocks::block_def,
    galaxy::{Galaxy, MAX_PLANET_SIZE, SIZE_STEP},
    planets::{
        create_planet, Generation, PlanetTerrain, PlanetType, Richness, WaterBody, HOME_X, HOME_Z,
        TUNNEL_WALL,
    },
    shapes::BlockAccess,
    world::World,
};

fn home(seed: i32) -> PlanetTerrain {
    let galaxy = Galaxy::new(seed);
    let body = galaxy.home_system().find_body("p2").unwrap();
    assert_eq!(body.size_blocks, 153_600);
    assert_eq!(body.config.generation, Generation::DeepOceans);
    PlanetTerrain::new(body.seed, body.config, Some(body.size_blocks))
}

#[test]
fn extra_size_range_is_reachable_only_on_new_life_planets() {
    assert_eq!(MAX_PLANET_SIZE, 2_304_000);
    let mut above_legacy = false;
    for seed in 0..24 {
        let new = Galaxy::new(seed);
        let old = Galaxy::with_generation(seed, Generation::Legacy);
        for (system, prior) in new.starter_systems.iter().zip(&old.starter_systems) {
            for b in &system.planets {
                assert_eq!(b.size_blocks % SIZE_STEP, 0);
                assert!(b.size_blocks <= MAX_PLANET_SIZE);
                let before = prior.find_body(&b.id).unwrap();
                assert!(before.size_blocks <= 2_048_000);
                if b.config.planet_type == PlanetType::Life && system.id != "home" {
                    above_legacy |= b.size_blocks > 2_048_000;
                } else {
                    assert_eq!(b.size_blocks, before.size_blocks);
                }
            }
            for moon in &system.moons {
                assert_eq!(moon.config.generation, Generation::DeepOceans);
            }
        }
    }
    assert!(above_legacy);
}

#[test]
fn planet_wide_survey_includes_ice_and_weights_by_surface_area() {
    let mut ratios = Vec::new();
    for seed in [12345, 9, 42, -1] {
        let terrain = home(seed);
        let sea = terrain.config.sea_level;
        assert!(terrain.height_at(HOME_X, HOME_Z) > sea);
        let mut wet = 0.;
        let mut total = 0.;
        let mut deep = 0;
        let mut trench = 0;
        for z in (-76_000..76_800).step_by(1600) {
            let area = (z as f64 * std::f64::consts::PI / 153_600.).cos();
            for x in (-76_400..76_800).step_by(800) {
                let depth = sea - terrain.life_polar_unfrozen_height_at(x, z);
                total += area;
                if depth > 0 {
                    wet += area;
                }
                if depth >= 64 {
                    deep += 1;
                }
                if depth >= 82 {
                    trench += 1;
                }
                assert!(depth <= sea - 14);
            }
        }
        let ratio = wet / total;
        assert!((0.40..=0.75).contains(&ratio), "seed {seed}, water {ratio}");
        assert!(
            deep > 1200 && trench > 20,
            "seed {seed}: {deep} deep, {trench} trench"
        );
        ratios.push(ratio);
    }
    assert!(ratios[2] - ratios[1] > 0.15);
}

#[test]
fn new_depths_keep_the_old_coasts_reefs_and_fresh_water() {
    let t = home(12345);
    let mut config = t.config;
    config.generation = Generation::SphericalPoles;
    let old = PlanetTerrain::new(t.seed, config, t.surface_size);
    assert_eq!(old.column_at(6536, -2680).under_water_depth, 49);
    assert_eq!(t.column_at(6536, -2680).under_water_depth, 72);
    assert_eq!(t.column_at(15_200, 12_800).under_water_depth, 87);
    for (x, z) in [
        (8, 8),
        (192, 0),
        (-300, -724),
        (8027, 73_400),
        (26_080, 56_000),
    ]
    .into_iter()
    .chain((-2048..2048).step_by(4).map(|x| (x, -724)))
    {
        let a = old.column_at(x, z);
        let b = t.column_at(x, z);
        assert_eq!(a.biome_name, b.biome_name);
        assert_eq!(a.water_body(), b.water_body());
        if a.under_water_depth <= 13 || a.water_body() != Some(WaterBody::Marine) {
            assert_eq!(
                (a.height, a.under_water_depth),
                (b.height, b.under_water_depth)
            );
        } else {
            assert!(b.under_water_depth >= a.under_water_depth);
        }
    }
}

#[test]
fn island_planets_have_deep_basins_and_sealed_trenches() {
    let mut config = create_planet(PlanetType::Ocean, Richness::Normal, None);
    let t = PlanetTerrain::new(12345, config, Some(153_600));
    config.generation = Generation::SphericalPoles;
    let old = PlanetTerrain::new(12345, config, Some(153_600));
    let mut deep = 0;
    for z in (-2048..2048).step_by(64) {
        for x in (-2048..2048).step_by(64) {
            let before = old.column_at(x, z);
            let col = t.column_at(x, z);
            if before.under_water_depth <= 10 {
                assert_eq!(col.height, before.height);
            }
            assert!(col.height >= 14);
            if col.under_water_depth >= 64 {
                deep += 1;
            }
        }
    }
    assert!(deep > 1500, "only {deep} deep samples");
    let mut world = World::new(t);
    let (x, z, _) = world.find_nearest_region(8., 8., "深海海盆").unwrap();
    assert!(world.terrain.column_at(x, z).under_water_depth >= 64);
    let trench = (-1104, 768);
    assert!(
        world
            .terrain
            .column_at(trench.0, trench.1)
            .under_water_depth
            >= 100
    );
    // Adjacent beds on the island slope differ by twelve blocks.
    let (sx, sz) = (-461, -970);
    let left = world.terrain.height_at(sx - 1, sz);
    let right = world.terrain.height_at(sx, sz);
    assert!((left - right).abs() >= 10);
    for (x, z) in [trench, (sx - 1, sz), (sx, sz)] {
        let ((cx, cz), _, _) = World::chunk_of(x, z);
        world.ensure_chunk(cx, cz);
        let col = world.terrain.column_at(x, z);
        let (bottom, top) = col.water_bounds();
        for y in bottom..=top {
            assert!(voxorb_core::block_ids::is_water(world.get_block(x, y, z)));
        }
        let rock = col.height - col.cover_depth;
        for y in rock - 5..=rock {
            assert!(block_def(world.get_block(x, y, z)).solid);
        }
    }
    let high_x = if left > right { sx - 1 } else { sx };
    for y in left.min(right) + 1..=left.max(right) {
        assert!(block_def(world.get_block(high_x, y, sz)).solid);
    }
}

#[test]
fn water_colors_follow_the_region_through_shallows_and_river_channels() {
    use voxorb_core::space_terrain::sample_visible_terrain_rgb;
    let t = home(12345);
    let sites = [(192, 0), (-300, -724), (602, 672), (-1264, 23328)];
    let [river, sea, tropical, temperate] = sites.map(|(x, z)| {
        let c = t.column_at(x, z);
        assert_eq!(c.water_color, t.column_at(x + 153_600, z).water_color);
        c.water_color.surface_tint(c.under_water_depth)
    });
    assert!(sea[2] > sea[1] && river[1] > river[2]);
    assert!(river[1] > tropical[1] && tropical[1] > tropical[2]);
    assert!(temperate[1] > temperate[0] && temperate[0] > temperate[2]);
    assert!(temperate[0] > tropical[0]);
    let [river, sea, tropical, temperate] =
        sites.map(|(x, z)| sample_visible_terrain_rgb(&t, x, z));
    assert!(sea[2] > sea[1] && river[1] > river[2]);
    assert!(tropical[1] > tropical[2] && temperate[0] > tropical[0]);

    // The same wetland extends across the biome boundary into the river,
    // even where the bed material and the plants change.
    for [(x, z), (nx, nz)] in [
        [(1535, -413), (1536, -413)],
        [(671, 687), (671, 688)],
        [(-1415, 23553), (-1414, 23553)],
    ] {
        let pond = t.column_at(x, z);
        let bank = t.column_at(nx, nz);
        assert!(pond.is_swamp_pool());
        assert!(!bank.is_swamp_pool() && bank.water_body() == Some(WaterBody::Fresh));
        assert_eq!(
            pond.water_color.surface_tint(1),
            bank.water_color.surface_tint(1)
        );
    }
}

#[test]
fn water_vertices_match_across_a_chunk_edge_after_digging_the_riverbed() {
    let mut world = World::new(home(12345));
    world.smooth_lighting = false;
    let sea = world.terrain.config.sea_level;
    let (x, z) = (1536, -413);
    let keys = [x - 1, x].map(|wx| World::chunk_of(wx, z).0);
    for (cx, cz) in keys {
        world.ensure_chunk(cx, cz);
    }
    assert_eq!(world.get_block(x - 1, sea, z), block::LOTUS_ROOT);
    assert_eq!(world.get_block(x, sea, z), block::WATER_GRASS);
    world.set_block(x, sea - 1, z, block::WATER, 0);
    let [left, right] = keys.map(|(cx, cz)| {
        let mesh = world.build_chunk_mesh(cx, cz, 1.).unwrap().transparent;
        let vertex = mesh
            .positions
            .iter()
            .position(|&[vx, vy, vz]| {
                vx == x as f32 && vz == z as f32 && vy > sea as f32 && vy < (sea + 1) as f32
            })
            .unwrap();
        mesh.colors[vertex]
    });
    assert_eq!(left, right);
    let color = world.terrain.column_at(x, z).water_color;
    assert!(left[3] > color.surface_tint(1)[3] && left[3] < color.surface_tint(2)[3]);
}

#[test]
fn shallow_water_turns_opaque_before_the_basins_and_trenches_darken() {
    use voxorb_core::{space_terrain::sample_visible_terrain_rgb, water::water_tint};
    let t = home(12345);
    let sites = [(-300, -724), (6536, -2680), (15_200, 12_800)];
    let [reef, plain, trench] = sites.map(|(x, z)| water_tint(t.column_at(x, z).under_water_depth));
    assert!(reef[3] < plain[3] && plain[3] == trench[3]);
    assert!(reef[1] > plain[1] && plain[1] > trench[1]);
    let [reef, plain, trench] = sites.map(|(x, z)| sample_visible_terrain_rgb(&t, x, z));
    assert!(reef[1] > plain[1] && plain[1] > trench[1]);
}

#[test]
fn freezing_keeps_river_lake_and_ocean_names_distinct() {
    // Frozen coordinates from the first continental save format.
    let galaxy = Galaxy::with_generation(12345, Generation::Continents);
    let b = galaxy.home_system().find_body("p2").unwrap();
    let t = PlanetTerrain::new(b.seed, b.config, Some(b.size_blocks));
    for (x, z, expected) in [
        (-74_843, 75_504, "冰封河道"),
        (1_957, 78_095, "冰封河道"), // same block on the reflected polar chart
        (-74_833, 75_504, "冰封河道"),
        (-74_843, 75_513, "冰封河道"), // one block of ice all the way to the bed
        (1_278, 55_900, "冰封湖泊"),
        (-8_824, 56_192, "冰封海洋"),
    ] {
        let col = t.column_at(x, z);
        assert_eq!(col.biome_name, expected, "{x}, {z}");
        assert!(col.has_ice_cap);
        assert_eq!(col.surface_block, block::ICE);
        assert_eq!(col.height, t.config.sea_level);
        assert_eq!(
            col.height - col.ice_depth - col.under_water_depth,
            t.life_polar_unfrozen_height_at(x, z)
        );
    }
    let river = t.column_at(1_957, 78_095);
    assert_eq!((river.ice_depth, river.under_water_depth), (1, 3));
    // A channel crossing an existing inlet must not rename the inlet.
    let mut config = t.config;
    config.generation = Generation::Legacy;
    let legacy = PlanetTerrain::new(t.seed, config, t.surface_size);
    assert_eq!(legacy.column_at(-74_843, 75_504).biome_name, "冰封河道");
    assert_eq!(legacy.column_at(-849, -74_252).biome_name, "冰封海洋");
}

#[test]
fn swamps_have_shallow_pools_separated_by_mud_banks() {
    for (generation, x0, z0, biome) in [
        (Generation::CURRENT, 592, 656, "热带沼泽"),
        (Generation::CURRENT, -1264, 23328, "温带沼泽"),
        (Generation::Continents, 592, 656, "热带沼泽"),
        (Generation::Continents, -1264, 23328, "温带沼泽"),
        (Generation::Legacy, 720, 528, "热带沼泽"),
    ] {
        let galaxy = Galaxy::with_generation(12345, generation);
        let body = galaxy.home_system().find_body("p2").unwrap();
        let mut world = World::new(PlanetTerrain::new(
            body.seed,
            body.config,
            Some(body.size_blocks),
        ));
        // Sample four adjacent chunks, including their shared edges.
        for dz in 0..2 {
            for dx in 0..2 {
                world.ensure_chunk(x0 / 16 + dx, z0 / 16 + dz);
            }
        }
        let mut wet = 0;
        let mut crossings = 0;
        let (mut leaves, mut flowers) = (0, 0);
        for z in z0 + 1..z0 + 31 {
            for x in x0 + 1..x0 + 31 {
                let col = world.terrain.column_at(x, z);
                assert_eq!(col.biome_name, biome);
                assert_eq!(col.surface_block, block::MUD);
                assert_eq!(world.terrain.height_at(x, z), col.height);
                if col.under_water_depth == 0 {
                    continue;
                }
                let level = col.fluid_level(body.config.sea_level);
                assert_eq!(level, col.height + 1);
                assert_eq!(world.get_block(x, col.height, z), block::MUD);
                // Mangrove roots may extend from the bank into a pool.
                if world.get_block(x, level, z) == block::MANGROVE_ROOTS {
                    continue;
                }
                let water = world.get_block(x, level, z);
                assert!(matches!(water, block::WATER | block::LOTUS_ROOT));
                let plant = world.get_block(x, level + 1, z);
                if water == block::LOTUS_ROOT {
                    assert!(col.is_swamp_pool());
                    match plant {
                        block::LOTUS_LEAF => leaves += 1,
                        block::LOTUS_FLOWER => flowers += 1,
                        _ => panic!("missing lotus at {x} {level} {z}"),
                    }
                } else {
                    assert!(!matches!(plant, block::LOTUS_LEAF | block::LOTUS_FLOWER));
                }
                wet += 1;
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let neighbor = world.get_block(x + dx, level, z + dz);
                    assert!(!voxorb_core::water::is_water_replaceable(neighbor));
                }
                if !is_water(world.get_block(x - 1, level, z)) {
                    crossings += 1;
                }
            }
        }
        assert!((180..450).contains(&wet), "{biome}: {wet}/900 wet");
        assert!(crossings > 45, "{biome}: too few separate pools");
        assert!(flowers > 0 && leaves > flowers && leaves + flowers < wet);
    }
}

#[test]
fn open_ocean_landings_have_a_continuous_water_column_and_a_clear_horizon() {
    let mut world = World::new(home(12345));
    let sea = world.terrain.config.sea_level;
    for region in ["热带海洋", "温带海洋", "冰封海洋"] {
        let (x, z, _) = world.find_nearest_region(8., 8., region).unwrap();
        let col = world.terrain.column_at(x, z);
        assert_eq!(col.biome_name, region);
        let bed = world.terrain.life_polar_unfrozen_height_at(x, z);
        assert!(sea - bed >= 64);
        let (_, y, _) = world.find_teleport_landing(x, z);
        assert!(y > sea as f32);
        for h in bed + 1..=sea - col.ice_depth {
            assert!(voxorb_core::block_ids::is_water(world.get_block(x, h, z)));
        }
        if region == "冰封海洋" {
            assert_eq!(world.get_block(x, sea, z), block::ICE);
        }
        // Sample independently of the search grid, including beyond the far clip.
        for dz in (-2048..=2048).step_by(43) {
            for dx in (-2048..=2048).step_by(43) {
                if dx * dx + dz * dz <= 2048 * 2048 {
                    assert!(world.terrain.life_polar_unfrozen_height_at(x + dx, z + dz) < sea);
                }
            }
        }
    }
}

#[test]
fn underwater_caves_expose_ore_below_six_solid_rock_layers() {
    let current = home(12345);
    let mut cfg = current.config;
    cfg.generation = Generation::SphericalPoles;
    let mut prior = World::new(PlanetTerrain::new(current.seed, cfg, current.surface_size));
    assert_ore_under_bed(&mut prior, 6536, -2680, "热带海洋");
    assert_ore_under_bed(&mut prior, -48_960, 56_000, "冰封海洋");

    let mut world = World::new(current);
    for (x0, z0, biome) in [
        (6520, -2680, "热带海洋"),
        (15_200, 12_800, "热带海洋"), // 87-block trench
        (136, -70, "砾石河床"),
        (26_080, 56_000, "冰封湖泊"),
        (-48_944, 56_000, "冰封海洋"),
        (8027, 73_400, "冰封河道"),
    ] {
        assert_ore_under_bed(&mut world, x0, z0, biome);
    }
}

fn assert_ore_under_bed(world: &mut World, x0: i32, z0: i32, biome: &str) {
    assert_eq!(world.terrain.column_at(x0, z0).biome_name, biome);
    let ((cx, cz), _, _) = World::chunk_of(x0, z0);
    // Unloaded neighbors would look like air at chunk edges.
    for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
        world.ensure_chunk(cx + dx, cz + dz);
    }
    let mut exposed = false;
    for z in cz * 16..cz * 16 + 16 {
        for x in cx * 16..cx * 16 + 16 {
            let col = world.terrain.column_at(x, z);
            assert!(col.under_water_depth > 0);
            let bed = world.terrain.life_polar_unfrozen_height_at(x, z);
            let rock = if col.has_ice_cap {
                bed
            } else {
                bed - col.cover_depth
            };
            assert!(voxorb_core::block_ids::is_water(world.get_block(
                x,
                bed + 1,
                z
            )));
            for y in rock - 5..=rock {
                assert!(
                    block_def(world.get_block(x, y, z)).solid,
                    "{biome} {x},{y},{z}"
                );
            }
            for y in 3..=rock - 6 {
                let id = world.get_block(x, y, z);
                assert_ne!(id, block::WATER);
                if !exposed
                    && is_ore_block(id)
                    && world.terrain.tunnel_metric_at(x, y, z) < TUNNEL_WALL
                {
                    exposed = [
                        (1, 0, 0),
                        (-1, 0, 0),
                        (0, 1, 0),
                        (0, -1, 0),
                        (0, 0, 1),
                        (0, 0, -1),
                    ]
                    .into_iter()
                    .any(|(dx, dy, dz)| world.get_block(x + dx, y + dy, z + dz) == block::AIR);
                }
            }
        }
    }
    assert!(exposed, "no exposed ore under {biome}");
}

#[test]
fn tunnels_cross_shorelines_at_chunk_boundaries() {
    let mut world = World::new(home(12345));
    for (x, y, z) in [(-1616, 87, -1398), (-2704, 78, -1552)] {
        assert!(world.terrain.column_at(x - 1, z).under_water_depth > 0);
        assert_eq!(world.terrain.column_at(x, z).under_water_depth, 0);
        for wx in [x - 1, x] {
            let ((cx, cz), _, _) = World::chunk_of(wx, z);
            world.ensure_chunk(cx, cz);
            assert!(world.terrain.tunnel_metric_at(wx, y, z) < 1.0);
            assert_eq!(world.get_block(wx, y, z), block::AIR, "{wx},{y},{z}");
        }
    }
}

#[test]
fn water_surface_ends_without_a_vertical_wall_at_the_distant_mesh() {
    let mut world = World::new(home(12345));
    let (x, z, _) = world.find_nearest_region(8., 8., "热带海洋").unwrap();
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    world.ensure_chunk(cx, cz);
    let surface = world.build_chunk_mesh(cx, cz, 1.).unwrap().transparent;
    assert_eq!(surface.positions.len(), 16 * 16 * 4);
    assert!(surface.normals.iter().all(|n| *n == [0., 1., 0.]));
    assert!(surface.colors.iter().all(|c| c[2] > c[1] && c[1] > c[0]));
}

#[test]
fn new_continents_wrap_at_the_date_line_and_over_the_poles() {
    let t = home(12345);
    for z in [-76_800, -60_000, -5_020, 0, 38_522, 76_799] {
        let west = t.column_at(-76_800, z);
        let east = t.column_at(76_800, z);
        assert_eq!(
            (west.height, west.biome_name),
            (east.height, east.biome_name)
        );
        assert!((west.height - t.height_at(76_799, z)).abs() <= 4);
    }
    for x in [0, 20_123, 76_799] {
        assert_eq!(t.height_at(x, 76_805), t.height_at(x - 76_800, 76_794));
    }
}

#[test]
fn spherical_caps_share_a_pole_and_keep_lower_latitudes_unchanged() {
    for ty in [
        PlanetType::Life,
        PlanetType::Desert,
        PlanetType::Scorched,
        PlanetType::Mineral,
        PlanetType::Ocean,
        PlanetType::Ice,
    ] {
        let mut cfg = create_planet(ty, Richness::Normal, None);
        cfg.generation = Generation::SphericalPoles;
        let terrain = PlanetTerrain::new(12345, cfg, Some(153_600));
        cfg.generation = Generation::Continents;
        let old = PlanetTerrain::new(12345, cfg, Some(153_600));
        let column = |t: &PlanetTerrain, x, z| {
            let c = t.column_at(x, z);
            (
                c.height,
                c.surface_block,
                c.biome_name,
                c.under_water_depth,
                c.moisture,
            )
        };
        for x in [-76_800, -42_703, 0, 1_452, 76_791] {
            for z in [-49_152, -18_009, 0, 2_343, 49_151] {
                assert_eq!(column(&terrain, x, z), column(&old, x, z), "{ty:?}");
            }
            for pole in [-76_800, 76_799] {
                assert_eq!(
                    column(&terrain, x, pole),
                    column(&terrain, 0, pole),
                    "{ty:?}"
                );
                let sign = pole.signum();
                assert_eq!(
                    column(&terrain, x, pole + 602 * sign),
                    column(&terrain, x + 76_800, pole - 601 * sign),
                    "{ty:?}"
                );
            }
        }
    }
}

#[test]
fn spherical_frozen_channel_retains_its_bed_on_the_reflected_chart() {
    let t = home(12345);
    for (x, z) in [(8027, 73_400), (-68_773, 80_199)] {
        let c = t.column_at(x, z);
        assert_eq!(c.biome_name, "冰封河道");
        assert_eq!((c.ice_depth, c.under_water_depth), (2, 7));
        assert_eq!(
            c.height - c.ice_depth - c.under_water_depth,
            t.life_polar_unfrozen_height_at(x, z)
        );
    }
}
