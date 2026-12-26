//! First/third-person perspective cycling and camera occlusion raymarch.

use crate::eclipse::Vec3d;
use std::f64::consts::PI;

pub const THIRD_PERSON_DISTANCE: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Perspective {
    #[default]
    First,
    ThirdBack,
    ThirdFront,
}

impl Perspective {
    pub fn next(self) -> Self {
        match self {
            Perspective::First => Perspective::ThirdBack,
            Perspective::ThirdBack => Perspective::ThirdFront,
            Perspective::ThirdFront => Perspective::First,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Perspective::First => "第一人称",
            Perspective::ThirdBack => "第三人称（背后）",
            Perspective::ThirdFront => "第三人称（正面）",
        }
    }
}

#[inline]
pub fn look_vector(yaw: f64, pitch: f64) -> Vec3d {
    let cp = pitch.cos();
    Vec3d::new(-yaw.sin() * cp, pitch.sin(), -yaw.cos() * cp)
}

#[inline]
pub fn perspective_offset(yaw: f64, pitch: f64, persp: Perspective, dist: f64) -> Vec3d {
    let look = look_vector(yaw, pitch);
    match persp {
        Perspective::First => Vec3d::ZERO,
        Perspective::ThirdBack => look.scale(-dist),
        Perspective::ThirdFront => look.scale(dist),
    }
}

#[inline]
pub fn perspective_rotation(
    yaw: f64,
    pitch: f64,
    roll: f64,
    persp: Perspective,
) -> (f64, f64, f64) {
    match persp {
        Perspective::ThirdFront => (yaw + PI, -pitch, -roll),
        _ => (yaw, pitch, roll),
    }
}

/// Linear march with 8-step binary refinement to prevent third-person camera clipping inside blocks.
pub fn unobstructed_distance<F>(max_dist: f64, mut blocked: F, step: f64) -> f64
where
    F: FnMut(f64) -> bool,
{
    if max_dist <= 0.0 || step <= 0.0 {
        return 0.0;
    }
    let mut prev = 0.0;
    let mut d = step.min(max_dist);
    loop {
        if blocked(d) {
            let mut lo = prev;
            let mut hi = d;
            for _ in 0..8 {
                let mid = (lo + hi) * 0.5;
                if blocked(mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return lo;
        }
        if d >= max_dist {
            return max_dist;
        }
        prev = d;
        d = (d + step).min(max_dist);
    }
}
