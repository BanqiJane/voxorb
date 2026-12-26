//! Space flight speeds, orbital radii/positions/velocities, and swept sphere entry.

use crate::eclipse::Vec3d;
use crate::galaxy::{CelestialBody, StarSystem};
use crate::orbits::{moon_orbit_basis, orbit_angle, orbit_angular_speed, planet_orbit_basis};
use crate::planet_frame::{
    orbit_radius_at_height, orbit_vector_to_surface, smooth_band, surface_coordinates,
    surface_frame, vector_heading, HANDOFF_ALTITUDE, SURFACE_EYE,
};
use std::ops::{Add, Sub};

pub const SPACE_UNITS_PER_LY: f64 = 400_000.0;

const STAR_MIN_BODY_RATIO: f64 = 1.8;
const MOON_START_MULTIPLIER: f64 = 2.6;
const MOON_GAP_RATIO: f64 = 1.3;
const MOON_SIBLING_HOST_RATIO: f64 = 2.2;
const MOON_SIBLING_STEP_RATIO: f64 = 0.4;
const MIN_MOON_GAP: f64 = 120.0;
const MIN_SIBLING_GAP: f64 = 240.0;
const STAR_ORBIT_OFFSET: f64 = 6.0;
const AU_ORBIT_SCALE: f64 = 36.0;
const ORBIT_INDEX_STEP: f64 = 4.0;
const STAR_CLEARANCE_RATIO: f64 = 5.0;
const STAR_OUTER_CLEARANCE_RATIO: f64 = 1.5;
const PLANET_GAP_RATIO: f64 = 6.0;
const SYSTEM_GAP_RATIO: f64 = 1.2;
const MIN_PLANET_GAP: f64 = 1200.0;

pub fn space_flight_speed(
    clearance: f64,
    nearest_distance: f64,
    boosted: bool,
    system_radius: f64,
) -> f64 {
    let (base, departure, interplanetary, empty_speed) = if boosted {
        (540.0, 1260.0, 28_000.0, 3_000_000.0)
    } else {
        (135.0, 315.0, 4_500.0, 480_000.0)
    };
    let dep = smooth_band(clearance, 15.0, 276.0);
    let inter = smooth_band(clearance, 276.0, 6000.0);
    let void_dist = (nearest_distance - system_radius.max(0.0)).max(0.0);
    let empty = smooth_band(void_dist, 45_000.0, SPACE_UNITS_PER_LY * 1.5) * inter;
    base + dep * departure + inter * interplanetary + empty * empty_speed
}

#[inline]
pub fn space_system_position(system: &StarSystem) -> Vec3d {
    Vec3d::new(
        system.x * SPACE_UNITS_PER_LY,
        system.y * SPACE_UNITS_PER_LY,
        system.z * SPACE_UNITS_PER_LY,
    )
}

#[inline]
pub fn space_planet_entry_radius(body: &CelestialBody) -> f64 {
    orbit_radius_at_height(body, HANDOFF_ALTITUDE + SURFACE_EYE)
}

pub fn space_system_radius(system: &StarSystem) -> f64 {
    let base = (36.0
        + 45.0 * system.star.luminosity.sqrt() * (5772.0 / system.star.temperature).powi(2))
        * 3.0;
    let largest = system
        .bodies()
        .into_iter()
        .map(space_planet_entry_radius)
        .fold(0.0_f64, f64::max);
    base.max(largest * STAR_MIN_BODY_RATIO)
}

pub fn space_moon_orbit(system: &StarSystem, moon: &CelestialBody) -> f64 {
    let Some(pid) = moon.parent_id.as_deref() else {
        return 0.0;
    };
    let Some(parent) = system.find_body(pid) else {
        return 0.0;
    };
    let siblings = system.planet_moons(pid);
    let host_r = space_planet_entry_radius(parent);
    let mut outer = host_r * MOON_START_MULTIPLIER;
    let mut prev = host_r;
    let mut min_gap = MIN_MOON_GAP;

    for (i, sib) in siblings.iter().enumerate() {
        let r = space_planet_entry_radius(sib);
        let host_step = if i == 0 {
            0.0
        } else {
            host_r * (MOON_SIBLING_HOST_RATIO + MOON_SIBLING_STEP_RATIO * (i - 1) as f64)
        };
        let gap = min_gap.max(MOON_GAP_RATIO * (prev + r)).max(host_step);
        let orbit = outer + r + gap;
        if sib.id == moon.id {
            return orbit;
        }
        outer = orbit + r;
        prev = r;
        min_gap = MIN_SIBLING_GAP;
    }
    outer
}

pub fn planet_system_outer_radius(system: &StarSystem, planet: &CelestialBody) -> f64 {
    let moons = system.planet_moons(&planet.id);
    if let Some(last) = moons.last() {
        space_moon_orbit(system, last) + space_planet_entry_radius(last)
    } else {
        space_planet_entry_radius(planet)
    }
}

pub fn space_planet_orbit(system: &StarSystem, body: &CelestialBody) -> f64 {
    if body.is_moon {
        return space_moon_orbit(system, body);
    }
    let star_r = space_system_radius(system);
    let lum_sqrt = system.star.luminosity.sqrt().max(1e-6);
    let mut prev_outer = star_r;
    let mut prev_r = star_r;
    let mut prev_sys_outer = star_r;

    for (i, planet) in system.planets.iter().enumerate() {
        let r = space_planet_entry_radius(planet);
        let outer = planet_system_outer_radius(system, planet);
        let norm_au = planet.orbit_au / lum_sqrt;
        let base =
            star_r * (STAR_ORBIT_OFFSET + AU_ORBIT_SCALE * norm_au + ORBIT_INDEX_STEP * i as f64);
        let clearance = if i == 0 {
            (star_r * STAR_CLEARANCE_RATIO).max(outer * STAR_OUTER_CLEARANCE_RATIO)
        } else {
            SYSTEM_GAP_RATIO * (prev_sys_outer + outer)
        };
        let gap = MIN_PLANET_GAP
            .max(PLANET_GAP_RATIO * (prev_r + r))
            .max(clearance);
        let orbit = base.max(prev_outer + outer + gap);
        if planet.id == body.id {
            return orbit;
        }
        prev_outer = orbit + outer;
        prev_r = r;
        prev_sys_outer = outer;
    }
    prev_outer
}

pub fn space_planet_position(system: &StarSystem, body: &CelestialBody, time: f64) -> Vec3d {
    let (parent_pos, basis) = if body.is_moon {
        let parent = body
            .parent_id
            .as_deref()
            .and_then(|id| system.find_body(id))
            .unwrap();
        (
            space_planet_position(system, parent, time),
            moon_orbit_basis(system, body),
        )
    } else {
        (space_system_position(system), planet_orbit_basis(body))
    };
    let orbit = space_planet_orbit(system, body);
    let a = orbit_angle(system, body, time);
    parent_pos
        .add(basis.u.scale(a.cos() * orbit))
        .add(basis.v.scale(a.sin() * orbit))
}

pub fn space_planet_velocity(system: &StarSystem, body: &CelestialBody, time: f64) -> Vec3d {
    let (parent_vel, basis) = if body.is_moon {
        let parent = body
            .parent_id
            .as_deref()
            .and_then(|id| system.find_body(id))
            .unwrap();
        (
            space_planet_velocity(system, parent, time),
            moon_orbit_basis(system, body),
        )
    } else {
        (Vec3d::ZERO, planet_orbit_basis(body))
    };
    let orbit = space_planet_orbit(system, body);
    let omega = orbit_angular_speed(system, body);
    let a = orbit_angle(system, body, time);
    let speed = orbit * omega;
    parent_vel
        .add(basis.u.scale(-a.sin() * speed))
        .add(basis.v.scale(a.cos() * speed))
}

pub fn surface_entry(
    direction: Vec3d,
    size: f64,
    forward: Vec3d,
    reference: Option<(f64, f64)>,
) -> (f64, f64, f64, f64) {
    let (x, z) = surface_coordinates(direction, size, reference);
    let frame = surface_frame(x, z, size, None);
    let (yaw, pitch) = vector_heading(orbit_vector_to_surface(frame, forward));
    (x, z, yaw, pitch.clamp(-1.05, 1.05))
}

pub fn sphere_entry_fraction(
    start: Vec3d,
    delta: Vec3d,
    center: Vec3d,
    radius: f64,
) -> Option<f64> {
    let a = delta.dot(delta);
    if a <= 1e-18 {
        return None;
    }
    let from = start.sub(center);
    let b = from.dot(delta);
    if b >= 0.0 {
        return None;
    }
    let c = from.dot(from) - radius * radius;
    if c <= 0.0 {
        return Some(0.0);
    }
    let disc = b * b - a * c;
    if disc < 0.0 {
        return None;
    }
    let t = c / (-b + disc.sqrt());
    if (0.0..=1.0).contains(&t) {
        Some(t)
    } else {
        None
    }
}

pub fn moving_sphere_entry_fraction(
    start: Vec3d,
    delta: Vec3d,
    center: Vec3d,
    next_center: Vec3d,
    radius: f64,
) -> Option<f64> {
    sphere_entry_fraction(start, delta.sub(next_center.sub(center)), center, radius)
}
