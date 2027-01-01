//! `voxorb_core`: Pure Rust simulation engine for Voxorb (voxel world, procedural planets,
//! astronomy, orbital mechanics, eclipses, fluids, crafting, mobs, boats, drops, and saves).

pub mod appearance;
pub mod block_ids;
pub mod blocks;
pub mod boats;
pub mod catalog;
pub mod container;
pub mod crafting;
pub mod drops;
pub mod dyes;
pub mod eclipse;
pub mod galaxy;
pub mod growth;
pub mod inventory;
pub mod leaf_textures;
pub mod mobs;
pub mod noise;
pub mod orbit_diagram;
pub mod orbits;
pub mod perspective;
pub mod planet_frame;
pub mod planets;
pub mod player;
pub mod shapes;
pub mod space_navigation;
pub mod space_terrain;
pub mod surface_topology;
pub mod terrain_common;
pub mod textures;
pub mod trees;
pub mod voyage;
pub mod water;
pub mod world;

#[cfg(test)]
mod tests {
    use super::*;
    use block_ids::{block, item};
    use blocks::ItemStack;
    use eclipse::{disc_coverage, eclipse_coverage, eclipse_label, Occluder, Vec3d};
    use galaxy::{Galaxy, SpectralClass, PLANET_SIZE_SCALE, SIZE_STEP};
    use mobs::{find_spawn_ground_y, mob_spec, Mob, MobKind, PASSIVE_KINDS};
    use orbits::{
        is_tidally_locked, orbit_period, rotation_period, solar_day_period, solar_time_of_day,
    };
    use perspective::{
        perspective_offset, perspective_rotation, unobstructed_distance, Perspective,
    };
    use planet_frame::{space_to_surface, surface_to_space, Pose};
    use planets::{create_planet, PlanetTerrain, PlanetType, Richness};
    use shapes::BlockAccess;
    use space_navigation::{
        space_planet_entry_radius, space_planet_orbit, space_planet_position, space_system_radius,
        sphere_entry_fraction,
    };
    use surface_topology::{nearest_surface_point, surface_block, surface_point};
    use terrain_common::build_distant_axis;
    use voyage::{decode_surface_position, encode_surface_position, VoyageStore};
    use water::WaterSim;
    use world::World;

    #[test]
    fn test_galaxy_determinism_and_home_system() {
        let mut g1 = Galaxy::new(12345);
        let mut g2 = Galaxy::new(12345);
        assert_eq!(g1.starter_systems.len(), 25);
        assert_eq!(g1.home_system().name, "晨曦系");
        assert_eq!(g1.home_system().star.class, SpectralClass::G);
        let p2 = g1.home_system().find_body("p2").unwrap();
        assert_eq!(p2.name, "青屿");
        assert_eq!(p2.config.planet_type, PlanetType::Life);
        assert_eq!(p2.size_blocks, 3072 * PLANET_SIZE_SCALE);
        assert_eq!(p2.seed, 12345);
        assert!((p2.orbit_au - 1.0).abs() < 1e-9);

        // Determinism across instances & distant cells
        let near1 = g1.systems_near(50.0, 0.0, 50.0, 24.0, 10);
        let near2 = g2.systems_near(50.0, 0.0, 50.0, 24.0, 10);
        assert!(!near1.is_empty());
        assert_eq!(near1.len(), near2.len());
        assert_eq!(near1[0].id, near2[0].id);
        assert_eq!(near1[0].planets.len(), near2[0].planets.len());

        // All life planets are inside their star's habitable zone & aligned to SIZE_STEP
        for sys in &g1.starter_systems {
            for p in &sys.planets {
                assert_eq!(p.size_blocks % SIZE_STEP, 0);
                if p.config.planet_type == PlanetType::Life {
                    assert!(p.in_habitable_zone);
                }
            }
        }
    }

    #[test]
    fn test_orbits_and_tidal_locking() {
        let g = Galaxy::new(12345);
        let home = g.home_system();
        let p2 = home.find_body("p2").unwrap();
        assert!((orbit_period(home, p2) - 1800.0).abs() < 1e-6);
        assert!((solar_day_period(home, p2) - 300.0).abs() < 1e-6);
        // Sidereal day is slightly shorter than solar day (~257.14s)
        assert!(rotation_period(home, p2) < 300.0);
        let t0 = solar_time_of_day(home, p2, 0.0, 0.0);
        let t1 = solar_time_of_day(home, p2, 150.0, 0.0);
        assert!(((t1 - t0).rem_euclid(1.0) - 0.5).abs() < 1e-6);

        // Innermost moon of home planet is tidally locked
        let moons = home.planet_moons("p2");
        assert!(!moons.is_empty());
        assert!(is_tidally_locked(home, moons[0]));
    }

    #[test]
    fn test_eclipse_classification() {
        assert!((disc_coverage(0.0, 0.01, 0.012) - 1.0).abs() < 1e-9);
        assert!((disc_coverage(0.0, 0.01, 0.005) - 0.25).abs() < 1e-9);
        assert_eq!(disc_coverage(0.05, 0.01, 0.01), 0.0);

        // Total eclipse
        let res_total = eclipse_coverage(
            Vec3d::ZERO,
            Vec3d::new(1000.0, 0.0, 0.0),
            10.0,
            &[Occluder {
                body_id: "m1".to_string(),
                position: Vec3d::new(100.0, 0.0, 0.0),
                radius: 2.0,
            }],
        );
        assert_eq!(eclipse_label(&res_total), Some("日全食"));

        // Transit (small occluder)
        let res_transit = eclipse_coverage(
            Vec3d::ZERO,
            Vec3d::new(1000.0, 0.0, 0.0),
            10.0,
            &[Occluder {
                body_id: "m2".to_string(),
                position: Vec3d::new(500.0, 0.0, 0.0),
                radius: 0.5,
            }],
        );
        assert_eq!(eclipse_label(&res_transit), Some("凌日"));

        // Occluder behind observer does not block sun
        let res_behind = eclipse_coverage(
            Vec3d::ZERO,
            Vec3d::new(1000.0, 0.0, 0.0),
            10.0,
            &[Occluder {
                body_id: "m3".to_string(),
                position: Vec3d::new(-100.0, 0.0, 0.0),
                radius: 50.0,
            }],
        );
        assert_eq!(res_behind.coverage, 0.0);
    }

    #[test]
    fn test_surface_topology_wrap_and_poles() {
        let size = 1024.0;
        let a = surface_point(100.0, 200.0, size);
        let b = surface_point(100.0 + size * 3.0, 200.0, size);
        assert!((a.x - b.x).abs() < 1e-9);
        assert!((a.z - b.z).abs() < 1e-9);

        // Crossing north pole reflects latitude and shifts longitude by half
        let p = surface_point(100.0, 520.0, size);
        assert!(p.flip_z);
        assert!((p.z - 504.0).abs() < 1e-9);
        assert!((p.x - (-412.0)).abs() < 1e-9);

        // Integer surface_block stays within [-size/2, size/2 - 1]
        let blk = surface_block(100, 520, 1024);
        assert!(blk.x >= -512 && blk.x < 512);
        assert!(blk.z >= -512 && blk.z < 512);
        assert!(blk.flip_z);

        let near = nearest_surface_point(-500.0, 0.0, 500.0, 0.0, size);
        assert!((near.x - 524.0).abs() < 1e-9);
    }

    #[test]
    fn test_planet_frame_roundtrip_and_space_navigation() {
        let g = Galaxy::new(12345);
        let home = g.home_system();
        let p2 = home.find_body("p2").unwrap();
        let center = space_planet_position(home, p2, 0.0);
        let pose = Pose {
            x: 120.0,
            y: 260.0,
            z: -80.0,
            yaw: 0.4,
            pitch: 0.2,
            roll: 0.0,
        };
        let sp = surface_to_space(p2, center, pose, None);
        let back = space_to_surface(p2, center, sp, Some((pose.x, pose.z)), None);
        assert!((back.x - pose.x).abs() < 1e-4);
        assert!((back.y - pose.y).abs() < 1e-4);
        assert!((back.z - pose.z).abs() < 1e-4);

        // Star > planets > moons clearance hierarchy
        let star_r = space_system_radius(home);
        for p in &home.planets {
            assert!(star_r > space_planet_entry_radius(p));
            assert!(space_planet_orbit(home, p) > star_r);
        }

        let t = sphere_entry_fraction(
            Vec3d::new(0.0, 0.0, 20.0),
            Vec3d::new(0.0, 0.0, -20.0),
            Vec3d::ZERO,
            10.0,
        );
        assert!((t.unwrap() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_crafting_recipes() {
        let mut grid: [Option<ItemStack>; 9] = Default::default();
        // Oak log -> 4 planks
        grid[0] = Some(ItemStack::new(block::LOG as u16, 1, None));
        assert!(crafting::find_matching_recipe(&grid, 2).is_none());
        let r = crafting::match_at(&grid, crafting::Station::Cutter).unwrap();
        assert_eq!(r.output_id, block::PLANKS as u16);
        assert_eq!(r.output_count, 4);

        // Diamond pickaxe (3x3)
        grid = Default::default();
        grid[0] = Some(ItemStack::new(item::DIAMOND, 1, None));
        grid[1] = Some(ItemStack::new(item::DIAMOND, 1, None));
        grid[2] = Some(ItemStack::new(item::DIAMOND, 1, None));
        grid[4] = Some(ItemStack::new(item::STICK, 1, None));
        grid[7] = Some(ItemStack::new(item::STICK, 1, None));
        let pick = crafting::find_matching_recipe(&grid, 3).unwrap();
        assert_eq!(pick.output_id, item::DIAMOND_PICKAXE);
        assert_eq!(pick.output_count, 1);
    }

    #[test]
    fn test_lava_and_water_reactions_and_flow() {
        let cfg = create_planet(PlanetType::Mineral, Richness::Normal, None);
        let terrain = PlanetTerrain::new(42, cfg, None);
        let mut world = World::new(terrain);
        world.ensure_chunk(0, 0);

        // Clear a flat stone test platform at y=180
        for z in 0..16 {
            for x in 0..16 {
                world.set_block(x, 180, z, block::STONE, 0);
                for y in 181..186 {
                    world.set_block(x, y, z, block::AIR, 0);
                }
            }
        }

        let mut sim = WaterSim::new();
        // Lava spreads at most 3 blocks horizontally
        world.set_block(8, 181, 8, block::LAVA, 0);
        sim.on_block_change(&mut world, 8, 181, 8, 0);
        sim.process(&mut world, 100_000, true);
        assert_eq!(world.get_block(11, 181, 8), block::LAVA);
        assert_eq!(world.get_block(12, 181, 8), block::AIR);

        // Water touching lava source creates OBSIDIAN
        world.set_block(8, 182, 8, block::WATER, 0);
        sim.on_block_change(&mut world, 8, 182, 8, 200_000);
        sim.process(&mut world, 300_000, true);
        assert_eq!(world.get_block(8, 181, 8), block::OBSIDIAN);

        // Infinite water: two sources with 1 gap in center of platform (away from chunk-edge drop)
        for x in 6..=10 {
            world.set_block(x, 181, 6, block::AIR, 0);
        }
        world.set_block(7, 181, 6, block::WATER, 0);
        world.set_block(9, 181, 6, block::WATER, 0);
        sim.on_block_change(&mut world, 7, 181, 6, 400_000);
        sim.on_block_change(&mut world, 9, 181, 6, 400_000);
        sim.process(&mut world, 500_000, true);
        assert_eq!(world.get_block(8, 181, 6), block::WATER);
        assert_eq!(world.get_meta(8, 181, 6), 0);
    }

    #[test]
    fn test_mobs_and_egg_laying() {
        assert_eq!(PASSIVE_KINDS.len(), 6);
        assert_eq!(mob_spec(MobKind::Chicken).egg_item, Some(item::EGG));
        assert_eq!(mob_spec(MobKind::Duck).egg_item, Some(item::DUCK_EGG));
        assert_eq!(mob_spec(MobKind::Goose).egg_item, Some(item::GOOSE_EGG));

        let mut chicken = Mob::new(1, MobKind::Chicken, 0.0, 100.0, 0.0, 0.0);
        assert_eq!(chicken.tick_egg(6.0, 0.005), Some(item::EGG));
        // Fleeing birds do not lay eggs
        chicken.flee_timer = 2.0;
        assert_eq!(chicken.tick_egg(6.0, 0.001), None);

        let cfg = create_planet(PlanetType::Life, Richness::Lush, None);
        let mut world = World::new(PlanetTerrain::new(12345, cfg, Some(153600)));
        let groups = world.available_regions();
        assert_eq!(groups.len(), 4);
        assert_eq!(groups[0].group, "热带");
        assert_eq!(groups[1].group, "温带");
        assert_eq!(groups[2].group, "寒带");
        assert_eq!(groups[3].group, "山地与水域");
        let total_biomes: usize = groups.iter().map(|g| g.labels.len()).sum();
        assert_eq!(total_biomes, 36);

        let (gx, gz, _) = world
            .find_nearest_region(0.0, 0.0, "温带草原")
            .expect("Lush life planet should locate Temperate Plains");
        assert!(
            world.find_nearest_region(0.0, 0.0, "雪原").is_some(),
            "Global latitude-band search should locate Polar Snow Plains"
        );
        assert!(
            world.find_nearest_region(0.0, 0.0, "瀑布崖").is_some(),
            "Waterfall lookup should locate Waterfall Cliff"
        );
        // Verify ocean teleport lands in true deep open ocean, never an inland river
        for ocean in ["热带海洋", "温带海洋", "冰封海洋"] {
            let (ox, oz, _) = world
                .find_nearest_region(0.0, 0.0, ocean)
                .unwrap_or_else(|| panic!("Should locate open {ocean}"));
            let col = world.terrain.column_at(ox, oz);
            assert_eq!(col.biome_name, ocean);
            let sea = world.terrain.config.sea_level;
            let bed = if ocean == "冰封海洋" {
                world.terrain.life_polar_unfrozen_height_at(ox, oz)
            } else {
                world.terrain.height_at(ox, oz)
            };
            assert!(
                bed <= sea - 6,
                "{ocean} teleport should land in deep open ocean (bed={bed}, sea={sea})"
            );
            for (dx, dz) in [(40, 0), (-40, 0), (0, 40), (0, -40)] {
                assert_eq!(
                    world.terrain.column_at(ox + dx, oz + dz).biome_name,
                    ocean,
                    "{ocean} teleport should be surrounded by open ocean, not a river"
                );
            }
        }
        let (ckey, _, _) = World::chunk_of(gx, gz);
        world.ensure_chunk(ckey.0, ckey.1);
        let mut found = false;
        for lx in 0..16 {
            for lz in 0..16 {
                if find_spawn_ground_y(&world, ckey.0 * 16 + lx, ckey.1 * 16 + lz, true).is_some() {
                    found = true;
                    break;
                }
            }
        }
        assert!(found, "Lush life planet should have grass spawn points");
    }

    #[test]
    fn test_perspective_distant_axis_and_voyage_polar_save() {
        assert_eq!(Perspective::First.next(), Perspective::ThirdBack);
        let off = perspective_offset(0.0, 0.0, Perspective::ThirdBack, 4.0);
        assert!((off.z - 4.0).abs() < 1e-6);
        let (y, p, _r) = perspective_rotation(0.5, 0.3, 0.0, Perspective::ThirdFront);
        assert!((p + 0.3).abs() < 1e-6);
        assert!((y - (0.5 + std::f64::consts::PI)).abs() < 1e-6);

        let d = unobstructed_distance(4.0, |dist| dist >= 2.25, 0.1);
        assert!((d - 2.25).abs() < 0.02);

        let axis = build_distant_axis(0, 40);
        assert_eq!(*axis.first().unwrap(), -40);
        assert_eq!(*axis.last().unwrap(), 40);
        assert!(axis.len() < 81);

        let (ex, ez, polar) = encode_surface_position(100.0, 520.0, 1024.0);
        assert!(polar);
        let (dx, dz) = decode_surface_position(ex, ez, polar, 1024.0);
        assert!((dx - 100.0).abs() < 1e-6);
        assert!((dz - 520.0).abs() < 1e-6);

        let store = VoyageStore::new(12345);
        let json = serde_json::to_string(&store).unwrap();
        let parsed: VoyageStore = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.latest_seed, 12345);
    }

    #[test]
    fn test_chunk_mesh_outward_ccw_winding() {
        let cfg = create_planet(PlanetType::Life, Richness::Normal, None);
        let mut world = World::new(PlanetTerrain::new(777, cfg, None));
        world.ensure_chunk(0, 0);
        // Place an isolated solid block & water block in the air so all 6 faces are emitted
        world.set_block(8, 200, 8, block::GRASS, 0);
        world.set_block(10, 200, 8, block::WATER, 0);
        let mesh = world.build_chunk_mesh(0, 0, 1.0).unwrap();

        let check_buf = |buf: &crate::world::MeshBuffer| {
            assert!(!buf.indices.is_empty());
            for tri in buf.indices.as_chunks::<3>().0 {
                let p0 = buf.positions[tri[0] as usize];
                let p1 = buf.positions[tri[1] as usize];
                let p2 = buf.positions[tri[2] as usize];
                let n = buf.normals[tri[0] as usize];
                let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
                let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
                let cross = [
                    e1[1] * e2[2] - e1[2] * e2[1],
                    e1[2] * e2[0] - e1[0] * e2[2],
                    e1[0] * e2[1] - e1[1] * e2[0],
                ];
                let dot = cross[0] * n[0] + cross[1] * n[1] + cross[2] * n[2];
                assert!(
                    dot > 0.0,
                    "Inverted triangle winding! normal={:?}, cross={:?}, p0={:?}, p1={:?}, p2={:?}",
                    n,
                    cross,
                    p0,
                    p1,
                    p2
                );
            }
        };

        check_buf(&mesh.opaque);
        check_buf(&mesh.transparent);
    }

    #[test]
    fn test_orbital_surface_map_and_orbit_diagram() {
        let g = Galaxy::new(12345);
        let home = g.home_system();
        let layout = orbit_diagram::create_orbit_diagram_layout(home);
        assert_eq!(layout.planets.len(), home.planets.len());
        assert!(layout.habitable_outer > layout.habitable_inner);
        assert!(layout.outer_extent > layout.star_radius);

        let scale = orbit_diagram::orbit_base_scale(&layout, 480.0, 260.0);
        let diams = orbit_diagram::compute_body_diameters(&layout, scale);
        assert!(diams.star_diameter > 0.0);
        let (lbl, w) = orbit_diagram::compute_orbit_scale_bar(&layout, scale, 110.0, 34.0);
        assert!(!lbl.is_empty());
        assert!(w >= 24.0);

        let pixels = space_terrain::build_orbital_surface_map(&home.planets[1], 32, 16);
        assert_eq!(pixels.len(), 32 * 16 * 4);
        assert!(pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }
}
