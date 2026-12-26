//! Frozen observations sampled from the JS generator for the same coordinates and seeds.
use voxorb_core::{
    galaxy::Galaxy,
    orbits::{orbit_period, rotation_period, solar_day_period},
    planets::{create_planet, Generation, PlanetTerrain, PlanetType, Richness},
    space_navigation::space_planet_position,
};

#[test]
fn seeded_bodies_and_motion_match_the_web_galaxy() {
    type Body = (
        i32,
        String,
        String,
        i32,
        i32,
        PlanetType,
        Option<Richness>,
        f64,
        f64,
        f64,
        f64,
        f64,
        f64,
    );
    let rows: Vec<Body> = serde_json::from_str(include_str!("fixtures/orbits.json")).unwrap();
    let mut g = Galaxy::with_generation(12345, Generation::Legacy);
    for (seed, sid, id, terrain, size, ty, life, year, rotation, day, x, y, z) in rows {
        if g.seed != seed {
            g = Galaxy::with_generation(seed, Generation::Legacy);
        }
        let sys = g.get_system(&sid).unwrap();
        let body = sys.find_body(&id).unwrap();
        let key = format!("{seed}/{sid}/{id}");
        assert_eq!(
            (body.seed, body.size_blocks, body.config.planet_type),
            (terrain, size, ty),
            "{key}"
        );
        if let Some(r) = life {
            assert_eq!(r, body.config.richness, "{key}");
        }
        let pos = space_planet_position(&sys, body, 83.125);
        for (label, measured, expected) in [
            ("orbit", orbit_period(&sys, body), year),
            ("rotation", rotation_period(&sys, body), rotation),
            ("day", solar_day_period(&sys, body), day),
            ("x", pos.x, x),
            ("y", pos.y, y),
            ("z", pos.z, z),
        ] {
            assert!(
                (measured - expected).abs() < 1e-6,
                "{key}/{label} = {measured}, expected {expected}"
            );
        }
    }
}

fn web_config(ty: PlanetType) -> voxorb_core::planets::PlanetConfig {
    let mut config = create_planet(ty, Richness::Normal, None);
    config.generation = Generation::Legacy;
    config
}

#[test]
fn six_planets_at_identical_coordinates() {
    type Sample = (PlanetType, i32, i32, i32, String);
    let samples: Vec<Sample> = serde_json::from_str(include_str!("fixtures/heights.json")).unwrap();
    let mut mismatch = Vec::new();
    for rows in samples.chunk_by(|a, b| a.0 == b.0) {
        let t = PlanetTerrain::new(12345, web_config(rows[0].0), Some(153600));
        for (ty, x, z, h, name) in rows {
            let col = t.column_at(*x, *z);
            if col.height != *h || col.biome_name != name {
                mismatch.push(format!(
                    "{ty:?} {x},{z} {} {} expected {h} {name}",
                    col.height, col.biome_name
                ));
            }
        }
    }
    assert!(mismatch.is_empty(), "{}", mismatch.join("\n"));
}

#[test]
fn ore_positions_match_the_current_web_mines() {
    use voxorb_core::block_ids::block::*;
    let ores = [
        COAL_ORE,
        IRON_ORE,
        GOLD_ORE,
        DIAMOND_ORE,
        DEEPSLATE_COAL_ORE,
        DEEPSLATE_IRON_ORE,
        DEEPSLATE_GOLD_ORE,
        DEEPSLATE_DIAMOND_ORE,
        COPPER_ORE,
        ALUMINUM_ORE,
        DEEPSLATE_COPPER_ORE,
        DEEPSLATE_ALUMINUM_ORE,
    ];
    type Veins = (PlanetType, i32, i32, [u32; 12], [u32; 12]);
    let samples: Vec<Veins> = serde_json::from_str(include_str!("fixtures/ores.json")).unwrap();
    let mut mismatch = Vec::new();
    for (ty, cx, cz, counts, positions) in samples {
        let terrain = PlanetTerrain::new(12345, web_config(ty), Some(153600));
        let chunk = terrain.generate_chunk(cx, cz);
        let mut actual = [0u32; 12];
        let mut indices = [0u32; 12];
        for (i, &id) in chunk.iter().enumerate() {
            if let Some(slot) = ores.iter().position(|&v| v == id) {
                actual[slot] += 1;
                indices[slot] = indices[slot].wrapping_mul(31).wrapping_add(i as u32);
            }
        }
        if actual != counts || indices != positions {
            mismatch.push(format!("{ty:?}/{cx}/{cz}: {actual:?} vs {counts:?}"));
        }
    }
    assert!(mismatch.is_empty(), "{}", mismatch.join("\n"));
}
