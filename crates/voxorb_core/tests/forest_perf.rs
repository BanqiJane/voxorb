//! Reproducible CPU benchmark. Run with --release --test forest_perf -- --ignored --nocapture.
use std::time::Instant;
use voxorb_core::{
    block_ids::block,
    growth::TreeStage,
    planets::{create_planet, PlanetTerrain, PlanetType, Richness},
    world::World,
};

#[test]
#[ignore = "CPU benchmark for a loaded forest and simultaneous plantings"]
fn forest_growth_cost() {
    let mut world = World::new(PlanetTerrain::new(
        12345,
        create_planet(PlanetType::Life, Richness::Lush, None),
        Some(153600),
    ));
    let (x, _, z) = world.find_nearest_region(8., 8., "温带阔叶林").unwrap();
    let center = (x.div_euclid(16), z.div_euclid(16));
    let mut counts = [0; 5];
    for dz in -6..=6 {
        for dx in -6..=6 {
            let key = (center.0 + dx, center.1 + dz);
            world.ensure_chunk(key.0, key.1);
            world.chunks.get_mut(&key).unwrap().mesh_revision = 1;
            for t in world.terrain.distant_trees(key.0, key.1) {
                use voxorb_core::growth::TreeStage::*;
                let i = match world.tree_stage(t.base) {
                    Some(Sapling) => 0,
                    Some(Young) => 1,
                    Some(Branching | Tall) => 2,
                    Some(Mature) => 3,
                    Some(Giant) => 4,
                    None => continue,
                };
                counts[i] += 1;
            }
        }
    }
    println!(
        "center {center:?}, chunks {}, stages {counts:?}",
        world.chunks.len()
    );
    let mut planted = Vec::new();
    for dz in -4..4 {
        for dx in -4..4 {
            let x = (center.0 + dx) * 16 + 8;
            let z = (center.1 + dz) * 16 + 8;
            world.set_block(x, 199, z, block::DIRT, 0);
            world.set_block(x, 200, z, block::SAPLING, 0);
            planted.push((x, 200, z));
        }
    }
    world.relight_dirty();
    for c in world.chunks.values_mut() {
        c.mesh_dirty = false;
    }
    let mut times = Vec::new();
    let mut changed = Vec::new();
    let mut max_chunks = 0;
    let mut meshes = Vec::new();
    for tick in 0..1200 {
        let start = Instant::now();
        std::hint::black_box(world.random_tick(tick, center));
        let update = start.elapsed().as_secs_f64() * 1000.;
        let n = world.light_dirty.len();
        max_chunks = max_chunks.max(n);
        world.relight_dirty();
        let lighting = start.elapsed().as_secs_f64() * 1000. - update;
        times.push(update);
        if n > 0 {
            changed.push(lighting);
        }
        if tick == 799 {
            println!("synchronized tick: {n} edited chunks, {update:.3} ms simulation, {lighting:.3} ms lighting");
        }
        if (799..863).contains(&tick) {
            let advanced = planted
                .iter()
                .filter(|&&base| world.tree_stage(base) == Some(TreeStage::Young))
                .count();
            assert_eq!(advanced, (tick - 798) as usize);
        }
        let jobs: Vec<_> = world
            .chunks
            .iter()
            .filter_map(|(&k, c)| c.mesh_dirty.then_some(k))
            .take(4)
            .collect();
        for k in jobs {
            let begin = Instant::now();
            std::hint::black_box(world.build_chunk_mesh(k.0, k.1, 1.0));
            meshes.push(begin.elapsed().as_secs_f64() * 1000.);
            world.chunks.get_mut(&k).unwrap().mesh_dirty = false;
        }
    }
    for (name, mut values) in [
        ("simulation", times),
        ("lighting on changes", changed),
        ("one mesh", meshes),
    ] {
        values.sort_by(f64::total_cmp);
        let n = values.len();
        if n != 0 {
            println!(
                "{name}: n={n}, mean={:.3} ms, p95={:.3} ms, peak={:.3} ms",
                values.iter().sum::<f64>() / n as f64,
                values[n * 95 / 100],
                values[n - 1]
            );
        }
    }
    println!("maximum edited chunks per tick: {max_chunks}");
}
