//! True-scale 2D star system orbit diagram layout, zoom/pan, body diameters, and scale bar.

use crate::galaxy::{CelestialBody, StarSystem};
use crate::planet_frame::space_planet_radius;
use crate::space_navigation::{space_moon_orbit, space_planet_orbit, space_system_radius};

pub const ORBIT_MIN_ZOOM: f64 = 0.6;
pub const ORBIT_DEFAULT_MAX_ZOOM: f64 = 240.0;

#[derive(Debug, Clone)]
pub struct OrbitMoonEntry {
    pub body: CelestialBody,
    pub id: String,
    pub parent_id: String,
    pub orbit: f64,
    pub radius: f64,
}

#[derive(Debug, Clone)]
pub struct OrbitPlanetEntry {
    pub body: CelestialBody,
    pub id: String,
    pub orbit_au: f64,
    pub orbit: f64,
    pub radius: f64,
    pub outer_radius: f64,
    pub moons: Vec<OrbitMoonEntry>,
}

#[derive(Debug, Clone)]
pub struct OrbitDiagramLayout {
    pub star_radius: f64,
    pub planets: Vec<OrbitPlanetEntry>,
    pub inner_orbit: f64,
    pub outer_extent: f64,
    pub habitable_inner: f64,
    pub habitable_outer: f64,
    pub units_per_au: f64,
    pub min_body_radius: f64,
    pub max_zoom: f64,
}

#[derive(Debug, Clone, Default)]
pub struct OrbitViewState {
    pub zoom: f64,
    pub center_x: f64,
    pub center_y: f64,
    pub follow_body_id: Option<String>,
}

impl OrbitViewState {
    pub fn reset() -> Self {
        Self {
            zoom: 1.0,
            center_x: 0.0,
            center_y: 0.0,
            follow_body_id: None,
        }
    }
}

/// Monotonically maps AU radius to orbital flight units so habitable zone rings align with planets.
pub fn au_to_orbit_units(planets: &[OrbitPlanetEntry], au: f64) -> f64 {
    if !au.is_finite() || au <= 0.0 || planets.is_empty() {
        return 0.0;
    }
    let mut prev_au = 0.0;
    let mut prev_orbit = 0.0;
    for entry in planets {
        if au <= entry.orbit_au {
            let span = entry.orbit_au - prev_au;
            let t = if span > 1e-12 {
                (au - prev_au) / span
            } else {
                1.0
            };
            return prev_orbit + t * (entry.orbit - prev_orbit);
        }
        prev_au = entry.orbit_au;
        prev_orbit = entry.orbit;
    }
    let last = planets.last().unwrap();
    let (prev_au, prev_orb) = if planets.len() > 1 {
        let p = &planets[planets.len() - 2];
        (p.orbit_au, p.orbit)
    } else {
        (0.0, 0.0)
    };
    let slope = if last.orbit_au > prev_au {
        (last.orbit - prev_orb) / (last.orbit_au - prev_au)
    } else {
        last.orbit / last.orbit_au.max(1e-6)
    };
    last.orbit + (au - last.orbit_au) * slope
}

pub fn create_orbit_diagram_layout(system: &StarSystem) -> OrbitDiagramLayout {
    let star_radius = space_system_radius(system);
    let mut min_body_radius = star_radius;

    let planets: Vec<OrbitPlanetEntry> = system
        .planets
        .iter()
        .map(|planet| {
            let orbit = space_planet_orbit(system, planet);
            let radius = space_planet_radius(planet);
            if radius < min_body_radius {
                min_body_radius = radius;
            }
            let moons: Vec<OrbitMoonEntry> = system
                .planet_moons(&planet.id)
                .into_iter()
                .map(|moon| {
                    let moon_orbit = space_moon_orbit(system, moon);
                    let moon_radius = space_planet_radius(moon);
                    if moon_radius < min_body_radius {
                        min_body_radius = moon_radius;
                    }
                    OrbitMoonEntry {
                        body: moon.clone(),
                        id: moon.id.clone(),
                        parent_id: planet.id.clone(),
                        orbit: moon_orbit,
                        radius: moon_radius,
                    }
                })
                .collect();
            let outer_radius = moons.last().map(|m| m.orbit + m.radius).unwrap_or(radius);
            OrbitPlanetEntry {
                body: planet.clone(),
                id: planet.id.clone(),
                orbit_au: planet.orbit_au,
                orbit,
                radius,
                outer_radius,
                moons,
            }
        })
        .collect();

    let max_planet_extent = planets
        .last()
        .map(|p| p.orbit + p.outer_radius)
        .unwrap_or(star_radius * 20.0);
    let habitable_inner = au_to_orbit_units(&planets, system.habitable_zone.inner);
    let habitable_outer = au_to_orbit_units(&planets, system.habitable_zone.outer);
    let outer_extent = max_planet_extent
        .max(habitable_outer)
        .max(star_radius * 20.0);
    let inner_orbit = planets
        .first()
        .map(|p| p.orbit)
        .unwrap_or(star_radius * 20.0);
    let units_per_au = planets
        .last()
        .filter(|p| p.orbit_au > 0.0)
        .map(|p| p.orbit / p.orbit_au)
        .unwrap_or(1.0);
    let max_zoom = (outer_extent / (min_body_radius * 6.0).max(120.0))
        .ceil()
        .clamp(40.0, ORBIT_DEFAULT_MAX_ZOOM);

    OrbitDiagramLayout {
        star_radius,
        planets,
        inner_orbit,
        outer_extent,
        habitable_inner,
        habitable_outer,
        units_per_au,
        min_body_radius,
        max_zoom,
    }
}

pub fn orbit_base_scale(layout: &OrbitDiagramLayout, width: f64, height: f64) -> f64 {
    let fit_radius = (width.min(height) * 0.43).max(24.0);
    fit_radius / layout.outer_extent.max(1e-6)
}

pub fn clamp_orbit_center(layout: &OrbitDiagramLayout, cx: f64, cy: f64) -> (f64, f64) {
    let limit = layout.outer_extent * 1.15;
    let dist = cx.hypot(cy);
    if dist <= limit || dist <= 1e-9 {
        return (cx, cy);
    }
    let f = limit / dist;
    (cx * f, cy * f)
}

pub fn world_to_screen(
    wx: f64,
    wy: f64,
    view: &OrbitViewState,
    width: f64,
    height: f64,
    scale: f64,
) -> (f64, f64) {
    (
        width * 0.5 + (wx - view.center_x) * scale,
        height * 0.5 + (wy - view.center_y) * scale,
    )
}

pub fn screen_to_world(
    sx: f64,
    sy: f64,
    view: &OrbitViewState,
    width: f64,
    height: f64,
    scale: f64,
) -> (f64, f64) {
    (
        view.center_x + (sx - width * 0.5) / scale,
        view.center_y + (sy - height * 0.5) / scale,
    )
}

pub fn zoom_orbit_view_at(
    layout: &OrbitDiagramLayout,
    view: &OrbitViewState,
    factor: f64,
    width: f64,
    height: f64,
    anchor_x: f64,
    anchor_y: f64,
) -> OrbitViewState {
    let base_scale = orbit_base_scale(layout, width, height);
    let old_scale = base_scale * view.zoom;
    let next_zoom = (view.zoom * factor).clamp(ORBIT_MIN_ZOOM, layout.max_zoom);
    let next_scale = base_scale * next_zoom;
    let (wx, wy) = screen_to_world(anchor_x, anchor_y, view, width, height, old_scale);
    let cx = wx - (anchor_x - width * 0.5) / next_scale;
    let cy = wy - (anchor_y - height * 0.5) / next_scale;
    let (clamped_x, clamped_y) = clamp_orbit_center(layout, cx, cy);
    OrbitViewState {
        zoom: next_zoom,
        center_x: clamped_x,
        center_y: clamped_y,
        follow_body_id: view.follow_body_id.clone(),
    }
}

pub struct BodyDiameters {
    pub star_diameter: f64,
    pub star_radius_world: f64,
    pub planet_min: f64,
    pub moon_min_base: f64,
}

impl BodyDiameters {
    pub fn planet_diameter(&self, radius: f64) -> f64 {
        let prop = self.star_diameter * (radius / self.star_radius_world.max(1e-6));
        prop.min(self.star_diameter * 0.78).max(self.planet_min)
    }

    pub fn moon_diameter(&self, radius: f64, host_diam: f64) -> f64 {
        let prop = self.star_diameter * (radius / self.star_radius_world.max(1e-6));
        let min_d = self.moon_min_base.min(host_diam * 0.55);
        prop.min(host_diam * 0.72).max(min_d)
    }
}

pub fn compute_body_diameters(layout: &OrbitDiagramLayout, scale: f64) -> BodyDiameters {
    let inner_orbit_px = layout.inner_orbit * scale;
    let star_true = 2.0 * layout.star_radius * scale;
    let star_nominal =
        (6.0 + 3.5 * ((layout.star_radius / layout.outer_extent) / 0.006)).clamp(6.0, 11.0);
    let star_floor = star_nominal.min((inner_orbit_px * 0.62).max(5.0));
    let star_diameter = star_floor.hypot(star_true);
    let planet_min = 3.0_f64.min(star_diameter * 0.42);
    let moon_min_base = 2.1_f64.min(planet_min * 0.72);
    BodyDiameters {
        star_diameter,
        star_radius_world: layout.star_radius,
        planet_min,
        moon_min_base,
    }
}

pub fn is_moon_resolved(moon_orbit_px: f64, host_diameter: f64) -> bool {
    moon_orbit_px >= (host_diameter * 0.7 + 3.0).max(7.0)
}

pub fn compute_focus_view(
    layout: &OrbitDiagramLayout,
    body_id: Option<&str>,
) -> (f64, Option<String>) {
    let Some(bid) = body_id else {
        let frame_r = (layout.star_radius * 14.0).max(layout.inner_orbit * 0.45);
        return (
            (layout.outer_extent / frame_r.max(1.0)).clamp(2.0, layout.max_zoom),
            None,
        );
    };
    for planet in &layout.planets {
        if planet.id == bid {
            let frame_r = if !planet.moons.is_empty() {
                planet.outer_radius * 1.45
            } else {
                (planet.radius * 14.0).max(layout.outer_extent * 0.04)
            };
            return (
                (layout.outer_extent / frame_r.max(1.0)).clamp(1.5, layout.max_zoom),
                Some(planet.id.clone()),
            );
        }
        for moon in &planet.moons {
            if moon.id == bid {
                let frame_r = (moon.orbit * 1.45).max(moon.radius * 18.0);
                return (
                    (layout.outer_extent / frame_r.max(1.0)).clamp(2.0, layout.max_zoom),
                    Some(planet.id.clone()),
                );
            }
        }
    }
    (1.0, None)
}

pub fn compute_orbit_scale_bar(
    layout: &OrbitDiagramLayout,
    scale: f64,
    max_width: f64,
    min_width: f64,
) -> (String, f64) {
    const AU_STEPS: [f64; 10] = [0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0];
    const UNIT_STEPS: [f64; 12] = [
        50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0, 50000.0, 100000.0,
        200000.0,
    ];

    let px_per_au = scale * layout.units_per_au;
    let mut chosen_au = None;
    for step in AU_STEPS {
        let px = step * px_per_au;
        if px >= min_width && px <= max_width {
            chosen_au = Some((step, px));
        }
    }
    if let Some((step, px)) = chosen_au {
        let label = if step >= 1.0 {
            format!("{} AU", step as i64)
        } else {
            format!("{step} AU")
        };
        return (label, px);
    }

    let mut chosen = (UNIT_STEPS[0], UNIT_STEPS[0] * scale);
    for step in UNIT_STEPS {
        let px = step * scale;
        if px <= max_width {
            chosen = (step, px);
        }
    }
    if chosen.1 < min_width {
        let fb = UNIT_STEPS
            .iter()
            .copied()
            .find(|&s| s * scale >= min_width)
            .unwrap_or(*UNIT_STEPS.last().unwrap());
        chosen = (fb, fb * scale);
    }
    (
        format!("{} 航行单位", chosen.0 as i64),
        chosen.1.clamp(24.0, max_width * 1.25),
    )
}
