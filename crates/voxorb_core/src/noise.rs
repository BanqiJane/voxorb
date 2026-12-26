//! Deterministic 32-bit hashing and 2D/3D value & fBm noise.

const KX: u32 = 0x27d4_eb2d;
const KY: u32 = 0x1656_67b1;
const KZ: u32 = 0xd3a2_646c;
const KS: u32 = 0x9e37_79b1;
const M1: u32 = 0x85eb_ca6b;
const M2: u32 = 0xc2b2_ae35;
const INV_U32: f64 = 1.0 / 4294967296.0;

#[inline]
pub fn mix(mut h: u32) -> u32 {
    h = (h ^ (h >> 15)).wrapping_mul(M1);
    h = (h ^ (h >> 13)).wrapping_mul(M2);
    h ^ (h >> 16)
}

#[inline]
pub fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// JS `(val) | 0` conversion for finite f64 values (mod 2^32 signed 32-bit).
#[inline]
pub fn js_to_i32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let t = v.trunc();
    let m = t.rem_euclid(4294967296.0) as u32;
    m as i32
}

#[inline]
pub fn hash2_u32(x: i32, y: i32, seed: i32) -> u32 {
    let h =
        (x as u32).wrapping_mul(KX) ^ (y as u32).wrapping_mul(KY) ^ (seed as u32).wrapping_mul(KS);
    mix(h)
}

#[inline]
pub fn hash2(x: i32, y: i32, seed: i32) -> f64 {
    hash2_u32(x, y, seed) as f64 * INV_U32
}

#[inline]
pub fn hash3_u32(x: i32, y: i32, z: i32, seed: i32) -> u32 {
    let h = (x as u32).wrapping_mul(KX)
        ^ (y as u32).wrapping_mul(KY)
        ^ (z as u32).wrapping_mul(KZ)
        ^ (seed as u32).wrapping_mul(KS);
    mix(h)
}

#[inline]
pub fn hash3(x: i32, y: i32, z: i32, seed: i32) -> f64 {
    hash3_u32(x, y, z, seed) as f64 * INV_U32
}

#[inline]
pub fn value_noise_2d(x: f64, y: f64, seed: i32) -> f64 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let xf = x - xi as f64;
    let yf = y - yi as f64;
    let u = smooth(xf);
    let v = smooth(yf);

    let a = hash2_u32(xi, yi, seed) as f64;
    let b = hash2_u32(xi.wrapping_add(1), yi, seed) as f64;
    let c = hash2_u32(xi, yi.wrapping_add(1), seed) as f64;
    let d = hash2_u32(xi.wrapping_add(1), yi.wrapping_add(1), seed) as f64;

    let ab = lerp(a, b, u);
    let cd = lerp(c, d, u);
    lerp(ab, cd, v) * INV_U32
}

pub fn fbm_2d(x: f64, y: f64, seed: i32, octaves: i32) -> f64 {
    let mut amp = 1.0;
    let mut freq = 1.0;
    let mut sum = 0.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp * value_noise_2d(x * freq, y * freq, seed.wrapping_add(i.wrapping_mul(131)));
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    if norm > 0.0 {
        sum / norm
    } else {
        0.0
    }
}

#[inline]
pub fn value_noise_3d(x: f64, y: f64, z: f64, seed: i32) -> f64 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let zi = z.floor() as i32;
    let xf = x - xi as f64;
    let yf = y - yi as f64;
    let zf = z - zi as f64;
    let u = smooth(xf);
    let v = smooth(yf);
    let w = smooth(zf);

    let x1 = xi.wrapping_add(1);
    let y1 = yi.wrapping_add(1);
    let z1 = zi.wrapping_add(1);

    let c000 = hash3_u32(xi, yi, zi, seed) as f64;
    let c100 = hash3_u32(x1, yi, zi, seed) as f64;
    let c010 = hash3_u32(xi, y1, zi, seed) as f64;
    let c110 = hash3_u32(x1, y1, zi, seed) as f64;
    let c001 = hash3_u32(xi, yi, z1, seed) as f64;
    let c101 = hash3_u32(x1, yi, z1, seed) as f64;
    let c011 = hash3_u32(xi, y1, z1, seed) as f64;
    let c111 = hash3_u32(x1, y1, z1, seed) as f64;

    let x00 = lerp(c000, c100, u);
    let x10 = lerp(c010, c110, u);
    let x01 = lerp(c001, c101, u);
    let x11 = lerp(c011, c111, u);

    let y0 = lerp(x00, x10, v);
    let y1v = lerp(x01, x11, v);
    lerp(y0, y1v, w) * INV_U32
}

pub fn fbm_3d(x: f64, y: f64, z: f64, seed: i32, octaves: i32) -> f64 {
    let mut amp = 1.0;
    let mut freq = 1.0;
    let mut sum = 0.0;
    let mut norm = 0.0;
    for i in 0..octaves {
        sum += amp
            * value_noise_3d(
                x * freq,
                y * freq,
                z * freq,
                seed.wrapping_add(i.wrapping_mul(131)),
            );
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    if norm > 0.0 {
        sum / norm
    } else {
        0.0
    }
}

/// Column-cached 3D value noise sampler matching `makeColumnNoise3D`.
pub struct ColumnNoise3D {
    xz00: u32,
    xz10: u32,
    xz01: u32,
    xz11: u32,
    u: f64,
    w: f64,
    sy: f64,
    oy: f64,
    last_yi: i32,
    s0: f64,
    s1: f64,
}

impl ColumnNoise3D {
    pub fn new(x: f64, z: f64, sy: f64, oy: f64, seed: i32) -> Self {
        let xi = x.floor() as i32;
        let zi = z.floor() as i32;
        let u = smooth(x - xi as f64);
        let w = smooth(z - zi as f64);
        let s = (seed as u32).wrapping_mul(KS);
        let x0 = (xi as u32).wrapping_mul(KX) ^ s;
        let x1 = (xi.wrapping_add(1) as u32).wrapping_mul(KX) ^ s;
        let z0 = (zi as u32).wrapping_mul(KZ);
        let z1 = (zi.wrapping_add(1) as u32).wrapping_mul(KZ);
        Self {
            xz00: x0 ^ z0,
            xz10: x1 ^ z0,
            xz01: x0 ^ z1,
            xz11: x1 ^ z1,
            u,
            w,
            sy,
            oy,
            last_yi: i32::MIN,
            s0: 0.0,
            s1: 0.0,
        }
    }

    #[inline]
    fn slice(&self, yi: i32) -> f64 {
        let yk = (yi as u32).wrapping_mul(KY);
        let c00 = mix(self.xz00 ^ yk) as f64;
        let c10 = mix(self.xz10 ^ yk) as f64;
        let c01 = mix(self.xz01 ^ yk) as f64;
        let c11 = mix(self.xz11 ^ yk) as f64;
        let a = lerp(c00, c10, self.u);
        let b = lerp(c01, c11, self.u);
        lerp(a, b, self.w) * INV_U32
    }

    #[inline]
    pub fn sample(&mut self, y: f64) -> f64 {
        let py = y * self.sy + self.oy;
        let yi = py.floor() as i32;
        if yi != self.last_yi {
            if yi == self.last_yi.wrapping_add(1) {
                self.s0 = self.s1;
                self.s1 = self.slice(yi.wrapping_add(1));
            } else {
                self.s0 = self.slice(yi);
                self.s1 = self.slice(yi.wrapping_add(1));
            }
            self.last_yi = yi;
        }
        lerp(self.s0, self.s1, smooth(py - yi as f64))
    }
}

/// Deterministic mulberry32 PRNG used for ore vein walks.
pub struct Mulberry32 {
    state: u32,
}

impl Mulberry32 {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) * INV_U32
    }
}
