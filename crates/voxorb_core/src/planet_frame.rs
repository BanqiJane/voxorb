//! Surface <-> orbit coordinate, pose, and velocity conversions.

use crate::eclipse::Vec3d;
use crate::galaxy::CelestialBody;
use crate::orbits::Quatd;
use crate::surface_topology::{nearest_surface_point, surface_point, wrap_surface_x};
use crate::terrain_common::{DEPTH, HEIGHT};
use std::f64::consts::{PI, TAU};
use std::ops::{Add, Sub};

pub const SURFACE_DATUM: f64 = (44 + DEPTH) as f64; // 104
pub const SURFACE_EYE: f64 = 1.62;
pub const ROLL_LEVEL_ALTITUDE: f64 = (HEIGHT - 16) as f64; // 236
pub const HANDOFF_ALTITUDE: f64 = (HEIGHT + 88) as f64; // 340
pub const APPROACH_ALTITUDE: f64 = 804.0;
pub const ATMOSPHERIC_FLIGHT_SPEED: f64 = 32.4;
pub const ATMOSPHERIC_CLIMB_SPEED: f64 = 22.5;
pub const SURFACE_FLIGHT_SPEED_BOOST: f64 = 7.5;
pub const SURFACE_FLIGHT_SPEED_GAIN: f64 = 2.0;
pub const FLIGHT_PITCH_LIMIT: f64 = PI * 0.5 - 0.001;

#[derive(Debug, Clone, Copy)]
pub struct SurfaceFrame {
    pub east: Vec3d,
    pub normal: Vec3d,
    pub south: Vec3d,
}

#[derive(Debug, Clone, Copy)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

#[inline]
pub fn smooth_band(value: f64, from: f64, to: f64) -> f64 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn space_planet_radius(body: &CelestialBody) -> f64 {
    let base = if body.is_moon { 5.0 } else { 12.0 };
    (base + body.size_blocks as f64 / 6400.0) * 3.0
}

#[inline]
pub fn surface_scale(body: &CelestialBody) -> f64 {
    PI * space_planet_radius(body) / body.size_blocks as f64
}

#[inline]
pub fn orbit_radius_at_height(body: &CelestialBody, y: f64) -> f64 {
    space_planet_radius(body) + (y - SURFACE_DATUM) * surface_scale(body)
}

#[inline]
pub fn surface_height_at_radius(body: &CelestialBody, radius: f64) -> f64 {
    (radius - space_planet_radius(body)) / surface_scale(body) + SURFACE_DATUM
}

#[inline]
pub fn surface_flight_speed_factor(feet_y: f64, boosted: bool) -> f64 {
    let gain = if boosted {
        SURFACE_FLIGHT_SPEED_BOOST
    } else {
        SURFACE_FLIGHT_SPEED_GAIN
    };
    1.0 + smooth_band(feet_y, ROLL_LEVEL_ALTITUDE, HANDOFF_ALTITUDE) * gain
}

pub fn surface_frame(x: f64, z: f64, size: f64, orientation: Option<Quatd>) -> SurfaceFrame {
    let lon = wrap_surface_x(x, size) / size * TAU;
    let lat = wrap_surface_x(z, 2.0 * size) / size * PI;
    let (sl, cl) = lon.sin_cos();
    let (sb, cb) = lat.sin_cos();
    let mut frame = SurfaceFrame {
        normal: Vec3d::new(sl * cb, cl * cb, sb),
        east: Vec3d::new(cl, -sl, 0.0),
        south: Vec3d::new(-sl * sb, -cl * sb, cb),
    };
    if let Some(q) = orientation {
        frame.east = q.rotate(frame.east);
        frame.normal = q.rotate(frame.normal);
        frame.south = q.rotate(frame.south);
    }
    frame
}

pub fn surface_coordinates(
    direction: Vec3d,
    size: f64,
    reference: Option<(f64, f64)>,
) -> (f64, f64) {
    let horiz = direction.x.hypot(direction.y);
    let z = (direction.z.atan2(horiz) / PI) * size;
    let mut x = wrap_surface_x((direction.x.atan2(direction.y) / TAU) * size, size);
    if let Some((rx, rz)) = reference {
        if horiz <= direction.z.abs() * 1e-12 {
            x = surface_point(rx, rz, size).x;
        }
        let n = nearest_surface_point(x, z, rx, rz, size);
        return (n.x, n.z);
    }
    (x, z)
}

#[inline]
pub fn surface_vector_to_orbit(frame: SurfaceFrame, v: Vec3d) -> Vec3d {
    frame
        .east
        .scale(v.x)
        .add(frame.normal.scale(v.y))
        .add(frame.south.scale(v.z))
}

#[inline]
pub fn orbit_vector_to_surface(frame: SurfaceFrame, v: Vec3d) -> Vec3d {
    Vec3d::new(frame.east.dot(v), frame.normal.dot(v), frame.south.dot(v))
}

/// Converts a local surface velocity `(east, up, south)` in blocks/sec into orbital space units/sec.
pub fn surface_velocity_to_orbit(
    body: &CelestialBody,
    x: f64,
    y: f64,
    z: f64,
    velocity: Vec3d,
    orientation: Option<Quatd>,
) -> Vec3d {
    let size = body.size_blocks as f64;
    let frame = surface_frame(x, z, size, None);
    let arc = PI * orbit_radius_at_height(body, y) / size;
    let cos_lat = frame.east.x * frame.normal.y - frame.east.y * frame.normal.x;
    let rel = surface_vector_to_orbit(
        frame,
        Vec3d::new(
            velocity.x * 2.0 * arc * cos_lat,
            velocity.y * surface_scale(body),
            velocity.z * arc,
        ),
    );
    orientation.map(|q| q.rotate(rel)).unwrap_or(rel)
}

#[inline]
pub fn flight_forward(yaw: f64, pitch: f64) -> Vec3d {
    let cp = pitch.cos();
    Vec3d::new(-yaw.sin() * cp, pitch.sin(), -yaw.cos() * cp)
}

#[inline]
pub fn vector_heading(dir: Vec3d) -> (f64, f64) {
    let h = dir.x.hypot(dir.z);
    let yaw = if h > 1e-10 {
        (-dir.x).atan2(-dir.z)
    } else {
        0.0
    };
    let pitch = dir
        .y
        .atan2(h)
        .clamp(-FLIGHT_PITCH_LIMIT, FLIGHT_PITCH_LIMIT);
    (yaw, pitch)
}

#[inline]
pub fn camera_axes(yaw: f64, pitch: f64) -> (Vec3d, Vec3d) {
    let right = Vec3d::new(yaw.cos(), 0.0, -yaw.sin());
    let up = Vec3d::new(
        yaw.sin() * pitch.sin(),
        pitch.cos(),
        yaw.cos() * pitch.sin(),
    );
    (right, up)
}

#[inline]
pub fn camera_right(yaw: f64, pitch: f64, roll: f64) -> Vec3d {
    let (right, up) = camera_axes(yaw, pitch);
    right.scale(roll.cos()).add(up.scale(roll.sin()))
}

pub fn orientation_from_axes(forward: Vec3d, right: Vec3d) -> (f64, f64, f64) {
    let h = forward.x.hypot(forward.z);
    let yaw = if h > 1e-10 {
        (-forward.x).atan2(-forward.z)
    } else {
        0.0
    };
    let pitch = forward.y.atan2(h);
    let (base_r, base_u) = camera_axes(yaw, pitch);
    let roll = right.dot(base_u).atan2(right.dot(base_r));
    (yaw, pitch, roll)
}

pub fn surface_to_space(
    body: &CelestialBody,
    center: Vec3d,
    pose: Pose,
    orientation: Option<Quatd>,
) -> Pose {
    let size = body.size_blocks as f64;
    let frame = surface_frame(pose.x, pose.z, size, orientation);
    let r = orbit_radius_at_height(body, pose.y);
    let pos = center.add(frame.normal.scale(r));
    let fwd = surface_vector_to_orbit(frame, flight_forward(pose.yaw, pose.pitch));
    let right = surface_vector_to_orbit(frame, camera_right(pose.yaw, pose.pitch, pose.roll));
    let (yaw, pitch, roll) = orientation_from_axes(fwd, right);
    Pose {
        x: pos.x,
        y: pos.y,
        z: pos.z,
        yaw,
        pitch,
        roll,
    }
}

pub fn space_to_surface(
    body: &CelestialBody,
    center: Vec3d,
    pose: Pose,
    reference: Option<(f64, f64)>,
    orientation: Option<Quatd>,
) -> Pose {
    let size = body.size_blocks as f64;
    let dir = Vec3d::new(pose.x, pose.y, pose.z).sub(center);
    let rel = orientation.map(|q| q.unrotate(dir)).unwrap_or(dir);
    let (sx, sz) = surface_coordinates(rel, size, reference);
    let frame = surface_frame(sx, sz, size, orientation);
    let sy = surface_height_at_radius(body, dir.length());
    let fwd = orbit_vector_to_surface(frame, flight_forward(pose.yaw, pose.pitch));
    let right = orbit_vector_to_surface(frame, camera_right(pose.yaw, pose.pitch, pose.roll));
    let (yaw, pitch, roll) = orientation_from_axes(fwd, right);
    Pose {
        x: sx,
        y: sy,
        z: sz,
        yaw,
        pitch,
        roll,
    }
}
