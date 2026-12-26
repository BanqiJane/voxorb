//! Angular radii, disc overlap area, multi-occluder eclipse coverage, and classification.

use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3d {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl std::ops::Add for Vec3d {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}
impl std::ops::Sub for Vec3d {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Vec3d {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn scale(self, s: f64) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn length_sq(self) -> f64 {
        self.dot(self)
    }

    #[inline]
    pub fn length(self) -> f64 {
        self.length_sq().sqrt()
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let l = self.length();
        if l < 1e-12 {
            Self::new(0.0, 1.0, 0.0)
        } else {
            self.scale(1.0 / l)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Occluder {
    pub body_id: String,
    pub position: Vec3d,
    pub radius: f64,
}

#[derive(Debug, Clone)]
pub struct DominantOccluder {
    pub body_id: String,
    pub coverage: f64,
    pub angular_radius: f64,
    pub separation: f64,
    pub distance: f64,
}

#[derive(Debug, Clone)]
pub struct EclipseResult {
    pub coverage: f64,
    pub sun_angular_radius: f64,
    pub sun_distance: f64,
    pub dominant: Option<DominantOccluder>,
}

#[inline]
pub fn angular_radius(radius: f64, distance: f64) -> f64 {
    if !distance.is_finite() || !radius.is_finite() || distance <= 1e-9 || radius <= 0.0 {
        return 0.0;
    }
    (radius / distance).clamp(0.0, 1.0).asin()
}

pub fn disc_coverage(separation: f64, sun_radius: f64, occluder_radius: f64) -> f64 {
    let r1 = sun_radius;
    let r2 = occluder_radius;
    let d = separation;
    if r1 <= 0.0 || r2 <= 0.0 || d >= r1 + r2 {
        return 0.0;
    }
    if r2 >= r1 && d <= r2 - r1 {
        return 1.0;
    }
    if r1 > r2 && d <= r1 - r2 {
        return (r2 / r1).powi(2);
    }
    if d <= 1e-9 {
        return (r2 / r1).powi(2).min(1.0);
    }
    let a1 = ((d * d + r1 * r1 - r2 * r2) / (2.0 * d * r1))
        .clamp(-1.0, 1.0)
        .acos();
    let a2 = ((d * d + r2 * r2 - r1 * r1) / (2.0 * d * r2))
        .clamp(-1.0, 1.0)
        .acos();
    let overlap = r1 * r1 * (a1 - a1.sin() * a1.cos()) + r2 * r2 * (a2 - a2.sin() * a2.cos());
    (overlap / (PI * r1 * r1)).clamp(0.0, 1.0)
}

pub fn eclipse_coverage(
    observer: Vec3d,
    sun_position: Vec3d,
    sun_radius: f64,
    occluders: &[Occluder],
) -> EclipseResult {
    let to_sun = sun_position - observer;
    let sun_distance = to_sun.length();
    let sun_angular_radius = angular_radius(sun_radius, sun_distance);
    let sun_dir = if sun_distance > 1e-12 {
        to_sun.scale(1.0 / sun_distance)
    } else {
        Vec3d::ZERO
    };

    let mut remaining = 1.0;
    let mut dominant: Option<DominantOccluder> = None;

    for occ in occluders {
        let rel = occ.position - observer;
        let dist = rel.length();
        if !dist.is_finite() || dist <= 1e-9 || dist >= sun_distance {
            continue;
        }
        let facing = rel.scale(1.0 / dist).dot(sun_dir);
        if facing <= 0.0 {
            continue;
        }
        let occ_ang = angular_radius(occ.radius, dist);
        let sep = facing.clamp(-1.0, 1.0).acos();
        let cov = disc_coverage(sep, sun_angular_radius, occ_ang);
        if cov > 0.0 {
            remaining *= 1.0 - cov;
            if dominant.as_ref().map(|d| cov > d.coverage).unwrap_or(true) {
                dominant = Some(DominantOccluder {
                    body_id: occ.body_id.clone(),
                    coverage: cov,
                    angular_radius: occ_ang,
                    separation: sep,
                    distance: dist,
                });
            }
        }
    }

    EclipseResult {
        coverage: (1.0 - remaining).clamp(0.0, 1.0),
        sun_angular_radius,
        sun_distance,
        dominant,
    }
}

pub fn eclipse_label(result: &EclipseResult) -> Option<&'static str> {
    let dom = result.dominant.as_ref()?;
    if result.coverage < 0.002 {
        return None;
    }
    if dom.coverage < 0.08 && dom.angular_radius < result.sun_angular_radius * 0.35 {
        return Some("凌日");
    }
    if result.coverage >= 0.995 {
        return if dom.angular_radius >= result.sun_angular_radius {
            Some("日全食")
        } else {
            Some("日环食")
        };
    }
    Some("日偏食")
}
