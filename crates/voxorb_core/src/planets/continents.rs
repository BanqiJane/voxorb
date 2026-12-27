//! Large-scale geography for new life worlds. Distances are surface blocks, independent
//! of the orbit renderer and of the number of chunks currently loaded.
use super::{smooth01, NoisePoint, HOME_X, HOME_Z};
use crate::noise::{hash2, lerp};

#[derive(Debug, Clone)]
pub(super) struct Continents {
    seed: i32,
    scale: f64,
    threshold: f64,
    size: Option<f64>,
}

impl Continents {
    pub(super) fn new(seed: i32, size: Option<i32>) -> Self {
        // Allow multiple basins even on a small moon. Larger planets contain more
        // continents instead of making an individual crossing take days.
        let scale = (8800.0 + 4200.0 * hash2(31, 17, seed))
            .min(size.map_or(f64::INFINITY, |n| (n as f64 / 5.0).max(512.0)));
        let mut map = Self {
            seed,
            scale,
            threshold: 0.5,
            size: size.map(f64::from),
        };
        if let Some(size) = map.size {
            // Equal-area latitude bands keep the polar rows from dominating. A
            // fixed budget works even at the largest size, once per terrain.
            let mut samples = Vec::with_capacity(48 * 48);
            for j in 0..48 {
                let z = ((j as f64 + 0.5) / 24.0 - 1.0).asin() * size / std::f64::consts::PI;
                for i in 0..48 {
                    let x = ((i as f64 + hash2(i, j, seed)) / 48.0 - 0.5) * size;
                    samples.push(map.plate(NoisePoint::flat(x, z)));
                }
            }
            // Islands, rivers and the spawn area change the final proportion slightly.
            let target = 0.42 + 0.32 * hash2(4, 37, seed ^ 0x47d1);
            let rank = (target * samples.len() as f64) as usize;
            map.threshold = *samples.select_nth_unstable_by(rank, f64::total_cmp).1;
        }
        map
    }

    fn plate(&self, p: NoisePoint) -> f64 {
        let s = self.seed;
        let q = p.divide(self.scale);
        let dx = (q.scale(4.1).fbm(s ^ 0x4872, 3) - 0.5) * 0.31;
        let dz = (q.scale(4.1).fbm(s ^ 0x5837, 3) - 0.5) * 0.31;
        let mass = q.offset(dx, dz).offset(43.0, -91.0).fbm(s ^ 0x57a1, 3);
        let bays = q.scale(6.0).offset(dx, dz).fbm(s ^ 0x382d, 3);
        mass + (bays - 0.5) * 0.152
    }

    /// The shore is around 0.43. Local relief is strongest inland, so small
    /// variations cannot pepper every deep basin with tiny islands.
    pub(super) fn sample(&self, p: NoisePoint, detail: f64) -> f64 {
        let mut land = self.plate(p);
        if let Some(size) = self.size.filter(|_| p.is_flat()) {
            let width = (self.scale * 0.55).min(size / 6.0);
            let blend = smooth01(1.0 - (size * 0.5 - p.x) / width);
            if blend > 0.0 {
                land = lerp(land, self.plate(p.offset(-size, 0.0)), blend);
            }
        }
        land = (land - self.threshold) * 1.25;
        let d = detail - 0.5;
        // Chains of islands follow broken ridges on the margins of the basins.
        let margin = smooth01((land + 0.26) / 0.10) * smooth01(-land / 0.08);
        if margin > 0.0 {
            let ridge = p.divide(1740.0).fbm(self.seed ^ 0x3962, 3);
            let arc = smooth01(1.0 - (ridge - 0.5).abs() / 0.093);
            land += margin * arc * smooth01((d + 0.08) / 0.26) * 0.29;
        }
        // Retain the spawn meadow and enough varied terrain for early resources.
        if p.is_flat() {
            let distance = (p.x - HOME_X as f64).hypot(p.z - HOME_Z as f64);
            let coast = 0.16 - distance / (self.scale * 0.65) + d * 0.09;
            land = land.max(coast);
        }
        0.43 + land.min(0.22) + d * lerp(0.09, 0.30, smooth01(land / 0.16))
    }

    /// Below the inner shelf, blend into an abyssal plain with separate trench
    /// and seamount fields. Even the highest deep ridges remain submerged.
    pub(super) fn seabed(&self, p: NoisePoint, land: f64, shore: f64) -> f64 {
        let offshore = 0.43 - land;
        let shelf = smooth01(offshore / 0.10);
        let abyss = smooth01((offshore - 0.085) / 0.13);
        let mut bed = -4.0 - 9.0 * shelf;
        if abyss > 0.0 {
            let s = self.seed;
            let fault = p.divide(2350.0).fbm(s ^ 0x4fc7, 3);
            let trench = smooth01(1.0 - (fault - 0.48).abs() / 0.045);
            let ridge = smooth01((p.divide(940.0).fbm(s ^ 0x28ce, 4) - 0.58) / 0.24);
            let plain = (p.divide(240.0).fbm(s ^ 0x71e3, 3) - 0.5) * 7.0;
            bed = lerp(bed, -47.0 + plain - 26.0 * trench + 31.0 * ridge, abyss);
        }
        lerp(shore, bed, smooth01(offshore / 0.055))
    }

    pub(super) fn lake(&self, p: NoisePoint, land: f64, elevation: f64) -> f64 {
        let basin = p.divide(1380.0).fbm(self.seed ^ 0x4b37, 3);
        let shore = p.divide(205.0).fbm(self.seed ^ 0x3ac6, 2);
        let depth = smooth01((basin + (shore - 0.5) * 0.14 - 0.70) / 0.10);
        let weight = smooth01((land - 0.45) / 0.05) * depth;
        lerp(elevation, elevation.min(-4.0 - 12.0 * depth), weight)
    }
}
