//! Spherical surface longitude wrapping, pole reflection, and nearest chart image.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfacePoint {
    pub x: f64,
    pub z: f64,
    pub flip_z: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SurfaceBlock {
    pub x: i32,
    pub z: i32,
    pub flip_z: bool,
}

/// Wraps `x` into `[-size/2, size/2)`.
#[inline]
pub fn wrap_surface_x(x: f64, size: f64) -> f64 {
    if size <= 0.0 {
        return x;
    }
    x - size * ((x + size * 0.5) / size).floor()
}

#[inline]
pub fn wrap_surface_x_i32(x: i32, size: i32) -> i32 {
    if size <= 0 {
        return x;
    }
    let half = size / 2;
    let m = (x + half).rem_euclid(size);
    m - half
}

/// Canonicalizes continuous `(x, z)` onto `x in [-size/2, size/2)`, `z in [-size/2, size/2]`.
pub fn surface_point(x: f64, z: f64, size: f64) -> SurfacePoint {
    if size <= 0.0 {
        return SurfacePoint {
            x,
            z,
            flip_z: false,
        };
    }
    let half = size * 0.5;
    if z.abs() <= half {
        return SurfacePoint {
            x: wrap_surface_x(x, size),
            z,
            flip_z: false,
        };
    }
    let band = ((z + half) / size).floor() as i64;
    let flip_z = (band & 1) != 0;
    let cx = wrap_surface_x(x + if flip_z { half } else { 0.0 }, size);
    let cz = (z - (band as f64) * size) * if flip_z { -1.0 } else { 1.0 };
    SurfacePoint {
        x: cx,
        z: cz,
        flip_z,
    }
}

/// Canonicalizes integer voxel `(x, z)` onto `[-size/2, size/2 - 1]`.
pub fn surface_block(x: i32, z: i32, size: i32) -> SurfaceBlock {
    if size <= 0 {
        return SurfaceBlock {
            x,
            z,
            flip_z: false,
        };
    }
    let half = size / 2;
    let band = (z + half).div_euclid(size);
    let flip_z = (band & 1) != 0;
    let cx = wrap_surface_x_i32(x + if flip_z { half } else { 0 }, size);
    let cz = if flip_z {
        band * size - 1 - z
    } else {
        z - band * size
    };
    SurfaceBlock {
        x: cx,
        z: cz,
        flip_z,
    }
}

/// Finds the periodic/polar chart image of `(x, z)` closest to `(ref_x, ref_z)`.
pub fn nearest_surface_point(x: f64, z: f64, ref_x: f64, ref_z: f64, size: f64) -> SurfacePoint {
    if size <= 0.0 {
        return SurfacePoint {
            x,
            z,
            flip_z: false,
        };
    }
    let half = size * 0.5;
    let point = surface_point(x, z, size);
    let ref_band = if ref_z.abs() <= half {
        0i64
    } else {
        ((ref_z + half) / size).floor() as i64
    };

    let mut best = SurfacePoint {
        x: point.x,
        z: point.z,
        flip_z: false,
    };
    let mut best_d2 = f64::INFINITY;

    for offset in [0i64, -1, 1] {
        let band = ref_band + offset;
        let flip = (band & 1) != 0;
        let base_x = point.x - if flip { half } else { 0.0 };
        let turns = ((base_x - ref_x + half) / size).floor();
        let image_x = base_x - turns * size;
        let image_z = (band as f64) * size + if flip { -point.z } else { point.z };
        let dx = image_x - ref_x;
        let dz = image_z - ref_z;
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best = SurfacePoint {
                x: image_x,
                z: image_z,
                flip_z: flip != point.flip_z,
            };
        }
    }
    best
}
