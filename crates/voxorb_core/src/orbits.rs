//! Planetary orbits, axial tilt, tidal locking, quaternions, and local solar time.

use crate::eclipse::Vec3d;
use crate::galaxy::{CelestialBody, StarSystem};
use crate::noise::hash2;
use std::f64::consts::{PI, TAU};
use std::ops::{Add, Sub};

pub const REFERENCE_YEAR_SECONDS: f64 = 1800.0;
pub const MIN_INNER_YEAR_SECONDS: f64 = 420.0;
pub const INITIAL_SOLAR_TIME: f64 = 0.05;

#[derive(Debug, Clone, Copy)]
pub struct Quatd {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Quatd {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    pub fn from_basis(x_axis: Vec3d, y_axis: Vec3d, z_axis: Vec3d) -> Self {
        let m00 = x_axis.x;
        let m01 = y_axis.x;
        let m02 = z_axis.x;
        let m10 = x_axis.y;
        let m11 = y_axis.y;
        let m12 = z_axis.y;
        let m20 = x_axis.z;
        let m21 = y_axis.z;
        let m22 = z_axis.z;

        let trace = m00 + m11 + m22;
        if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            Self {
                w: 0.25 * s,
                x: (m21 - m12) / s,
                y: (m02 - m20) / s,
                z: (m10 - m01) / s,
            }
        } else if m00 > m11 && m00 > m22 {
            let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
            Self {
                w: (m21 - m12) / s,
                x: 0.25 * s,
                y: (m01 + m10) / s,
                z: (m02 + m20) / s,
            }
        } else if m11 > m22 {
            let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
            Self {
                w: (m02 - m20) / s,
                x: (m01 + m10) / s,
                y: 0.25 * s,
                z: (m12 + m21) / s,
            }
        } else {
            let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
            Self {
                w: (m10 - m01) / s,
                x: (m02 + m20) / s,
                y: (m12 + m21) / s,
                z: 0.25 * s,
            }
        }
    }

    #[inline]
    pub fn rotate(self, v: Vec3d) -> Vec3d {
        let qv = Vec3d::new(self.x, self.y, self.z);
        let t = qv.cross(v).scale(2.0);
        v.add(t.scale(self.w)).add(qv.cross(t))
    }

    #[inline]
    pub fn unrotate(self, v: Vec3d) -> Vec3d {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
        .rotate(v)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct OrbitBasis {
    pub u: Vec3d,
    pub v: Vec3d,
    pub n: Vec3d,
}

#[inline]
pub fn wrap(value: f64, period: f64) -> f64 {
    ((value % period) + period) % period
}

#[inline]
pub fn rotate_around(v: Vec3d, axis: Vec3d, angle: f64) -> Vec3d {
    let c = angle.cos();
    let s = angle.sin();
    v.scale(c)
        .add(axis.cross(v).scale(s))
        .add(axis.scale(axis.dot(v) * (1.0 - c)))
}

#[inline]
pub fn perpendicular(v: Vec3d) -> Vec3d {
    let r = if v.x.abs() < 0.9 {
        Vec3d::new(1.0, 0.0, 0.0)
    } else {
        Vec3d::new(0.0, 0.0, 1.0)
    };
    r.sub(v.scale(r.dot(v))).normalize()
}

pub fn orbit_period(system: &StarSystem, body: &CelestialBody) -> f64 {
    if body.is_moon {
        let step = 1.0 + body.moon_index as f64 * 1.1;
        return (150.0 + (hash2(73, 29, body.seed) * 110.0).floor()) * step * step.sqrt();
    }
    let kepler = |b: &CelestialBody| b.orbit_au * (b.orbit_au / system.star.mass).sqrt();
    let inner = system.planets.first().map(kepler).unwrap_or(1.0).max(1e-6);
    let scale = REFERENCE_YEAR_SECONDS.max(MIN_INNER_YEAR_SECONDS / inner);
    kepler(body) * scale
}

pub fn orbit_angular_speed(system: &StarSystem, body: &CelestialBody) -> f64 {
    TAU / orbit_period(system, body)
}

pub fn is_tidally_locked(system: &StarSystem, body: &CelestialBody) -> bool {
    if !body.is_moon || body.moon_index != 0 {
        return false;
    }
    let Some(pid) = body.parent_id.as_deref() else {
        return false;
    };
    let Some(parent) = system.find_body(pid) else {
        return false;
    };
    orbit_period(system, body) < orbit_period(system, parent)
}

pub fn orbit_angle(system: &StarSystem, body: &CelestialBody, seconds: f64) -> f64 {
    let period = orbit_period(system, body);
    wrap(body.angle + (seconds % period) / period * TAU, TAU)
}

pub fn planet_orbit_basis(body: &CelestialBody) -> OrbitBasis {
    let cn = body.node.cos();
    let sn = body.node.sin();
    let ci = body.inclination.cos();
    let si = body.inclination.sin();
    let u = Vec3d::new(cn, 0.0, -sn);
    let v = Vec3d::new(sn * ci, -si, cn * ci);
    let n = v.cross(u).normalize();
    OrbitBasis { u, v, n }
}

pub fn planet_spin_axis(body: &CelestialBody) -> Vec3d {
    let b = planet_orbit_basis(body);
    rotate_around(b.n, b.u, body.axial_tilt).normalize()
}

pub fn moon_orbit_basis(system: &StarSystem, moon: &CelestialBody) -> OrbitBasis {
    let host = moon
        .parent_id
        .as_deref()
        .and_then(|id| system.find_body(id));
    let spin_axis = host
        .map(planet_spin_axis)
        .unwrap_or_else(|| planet_spin_axis(moon));
    let base = perpendicular(spin_axis);
    let eq_side = spin_axis.cross(base);
    let u = base
        .scale(moon.node.cos())
        .add(eq_side.scale(moon.node.sin()))
        .normalize();
    let side = spin_axis.cross(u);
    let n = spin_axis
        .scale(moon.inclination.cos())
        .add(side.scale(moon.inclination.sin()))
        .normalize();
    let v = u.cross(n).normalize();
    OrbitBasis { u, v, n }
}

pub fn body_spin_axis(system: &StarSystem, body: &CelestialBody) -> Vec3d {
    if body.is_moon {
        let b = moon_orbit_basis(system, body);
        rotate_around(b.n, b.u, body.axial_tilt).normalize()
    } else {
        planet_spin_axis(body)
    }
}

pub fn solar_day_period(system: &StarSystem, body: &CelestialBody) -> f64 {
    if is_tidally_locked(system, body) {
        let parent = body
            .parent_id
            .as_deref()
            .and_then(|id| system.find_body(id))
            .unwrap();
        let diff = (orbit_angular_speed(system, body) - orbit_angular_speed(system, parent)).abs();
        return TAU / diff.max(1e-9);
    }
    if system.id == "home" && body.id == "p2" {
        return 300.0;
    }
    220.0 + (hash2(87, 19, body.seed) * 301.0).floor()
}

pub fn rotation_angular_speed(system: &StarSystem, body: &CelestialBody) -> f64 {
    if is_tidally_locked(system, body) {
        return orbit_angular_speed(system, body);
    }
    let host = body
        .parent_id
        .as_deref()
        .and_then(|id| system.find_body(id))
        .unwrap_or(body);
    orbit_angular_speed(system, host) + TAU / solar_day_period(system, body)
}

pub fn rotation_period(system: &StarSystem, body: &CelestialBody) -> f64 {
    TAU / rotation_angular_speed(system, body)
}

// The spin phase is measured from the body's own orbital basis. Keep it
// independent of the longitude correction used by the surface clock.
fn spin_phase(system: &StarSystem, body: &CelestialBody, seconds: f64) -> f64 {
    if is_tidally_locked(system, body) {
        let host = body
            .parent_id
            .as_deref()
            .and_then(|id| system.find_body(id))
            .unwrap();
        let phase = (orbit_angle(system, body, seconds) - orbit_angle(system, host, seconds)) / TAU;
        return INITIAL_SOLAR_TIME + phase;
    }
    let period = solar_day_period(system, body);
    INITIAL_SOLAR_TIME + (seconds % period) / period
}

pub fn solar_time_of_day(
    system: &StarSystem,
    body: &CelestialBody,
    seconds: f64,
    longitude_x: f64,
) -> f64 {
    let size = body.size_blocks as f64;
    let mut lon = (longitude_x % size) / size;
    if let Some(host) = body
        .parent_id
        .as_deref()
        .and_then(|id| system.find_body(id))
    {
        // A moon's zero direction differs from its parent's orbit around the
        // star. Project the parent's reference direction onto the moon's equator.
        let reference = planet_orbit_basis(host).u;
        let x = moon_orbit_basis(system, body).u;
        let y = body_spin_axis(system, body).cross(x);
        lon += reference.dot(y).atan2(reference.dot(x)) / TAU;
    }
    wrap(spin_phase(system, body, seconds) + lon, 1.0)
}

pub fn seconds_for_solar_time(
    system: &StarSystem,
    body: &CelestialBody,
    seconds: f64,
    longitude_x: f64,
    time_of_day: f64,
) -> f64 {
    let rem = wrap(
        time_of_day - solar_time_of_day(system, body, seconds, longitude_x),
        1.0,
    );
    if rem > 1.0 - 1e-12 {
        seconds
    } else {
        seconds + rem * solar_day_period(system, body)
    }
}

pub fn rotation_angle(system: &StarSystem, body: &CelestialBody, seconds: f64) -> f64 {
    let host = body
        .parent_id
        .as_deref()
        .and_then(|id| system.find_body(id))
        .unwrap_or(body);
    wrap(
        orbit_angle(system, host, seconds) + TAU * wrap(spin_phase(system, body, seconds), 1.0)
            - PI,
        TAU,
    )
}

pub fn body_orientation(system: &StarSystem, body: &CelestialBody, seconds: f64) -> Quatd {
    let spin_axis = body_spin_axis(system, body);
    let r = if body.is_moon {
        moon_orbit_basis(system, body).u
    } else {
        planet_orbit_basis(body).u
    };
    let x0 = r.sub(spin_axis.scale(r.dot(spin_axis))).normalize();
    let y0 = spin_axis.cross(x0);
    let phase = rotation_angle(system, body, seconds);
    let cp = phase.cos();
    let sp = phase.sin();
    let x_axis = x0.scale(cp).sub(y0.scale(sp));
    let y_axis = x0.scale(sp).add(y0.scale(cp));
    Quatd::from_basis(x_axis, y_axis, spin_axis)
}

pub fn star_direction(
    system: &StarSystem,
    body: &CelestialBody,
    seconds: f64,
    positions: Option<(Vec3d, Vec3d)>,
) -> Vec3d {
    if let Some((body_pos, star_pos)) = positions {
        return star_pos.sub(body_pos).normalize();
    }
    let host = body
        .parent_id
        .as_deref()
        .and_then(|id| system.find_body(id))
        .unwrap_or(body);
    let b = planet_orbit_basis(host);
    let a = orbit_angle(system, host, seconds);
    b.u.scale(a.cos())
        .add(b.v.scale(a.sin()))
        .scale(-1.0)
        .normalize()
}

/// Returns sun direction in local surface tangent frame `(east, up, south)`.
pub fn surface_sun_direction(
    system: &StarSystem,
    body: &CelestialBody,
    seconds: f64,
    x: f64,
    z: f64,
    positions: Option<(Vec3d, Vec3d)>,
) -> Vec3d {
    let dir = body_orientation(system, body, seconds)
        .unrotate(star_direction(system, body, seconds, positions));
    let size = body.size_blocks as f64;
    let lon = x / size * TAU;
    let lat = z / size * PI;
    let (sl, cl) = lon.sin_cos();
    let (sb, cb) = lat.sin_cos();
    let normal = Vec3d::new(sl * cb, cl * cb, sb);
    let east = Vec3d::new(cl, -sl, 0.0);
    let south = Vec3d::new(-sl * sb, -cl * sb, cb);
    Vec3d::new(east.dot(dir), normal.dot(dir), south.dot(dir))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::galaxy::Galaxy;

    #[test]
    fn test_moon_orbital_speeds_and_rotation() {
        let mut galaxy = Galaxy::new(12345);
        // Find a planet with at least 2 moons across starter systems
        let mut found_multi_moon = false;
        for sys in galaxy.systems_near(0.0, 0.0, 0.0, 40.0, 24) {
            for planet in &sys.planets {
                let moons = sys.planet_moons(&planet.id);
                if moons.len() >= 2 {
                    found_multi_moon = true;
                    let w0 = orbit_angular_speed(&sys, moons[0]);
                    let w1 = orbit_angular_speed(&sys, moons[1]);
                    assert!(
                        w0 > w1 * 1.5,
                        "inner moon should orbit significantly faster than outer moon ({w0} vs {w1})"
                    );
                    // Both moons must visibly rotate around their own spin axis over time
                    for m in moons {
                        let q0 = body_orientation(&sys, m, 0.0);
                        let q1 = body_orientation(&sys, m, 30.0);
                        let eq0 = q0.rotate(Vec3d::new(1.0, 0.0, 0.0));
                        let eq1 = q1.rotate(Vec3d::new(1.0, 0.0, 0.0));
                        let dot_eq = eq0.dot(eq1).clamp(-1.0, 1.0);
                        assert!(
                            dot_eq < 0.995,
                            "moon {} equatorial axis should rotate over 30s (dot={})",
                            m.id,
                            dot_eq
                        );
                        // Polar axis (+Z in local body frame) stays aligned with body_spin_axis
                        let pole0 = q0.rotate(Vec3d::new(0.0, 0.0, 1.0));
                        let spin = body_spin_axis(&sys, m);
                        assert!(
                            pole0.dot(spin) > 0.9999,
                            "moon {} local +Z must match body_spin_axis",
                            m.id
                        );
                    }
                }
            }
        }
        assert!(
            found_multi_moon,
            "expected at least one multi-moon planet in nearby galaxy"
        );
    }
}
