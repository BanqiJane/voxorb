//! A seeded life history. The circulation, convective shield and eye evolve
//! separately. Evaluate at any age, including during forecast playback.
use super::smooth;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Disturbance,
    Depression,
    Storm,
    Intensifying,
    Mature,
    Replacement,
    Weakening,
    Remnant,
}

impl Stage {
    pub fn name(self) -> &'static str {
        match self {
            Self::Disturbance => "热带扰动",
            Self::Depression => "热带低压",
            Self::Storm => "热带风暴",
            Self::Intensifying => "增强期",
            Self::Mature => "成熟期",
            Self::Replacement => "眼墙置换",
            Self::Weakening => "减弱期",
            Self::Remnant => "残余低压",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Tropical {
    pub stage: Stage,
    /// Peak wind relative to a fully developed system.
    pub intensity: f32,
    pub eye_radius: f32,
    pub opening: f32,
    pub shield: f32,
    pub replacement: f32,
    /// Radii of the two wind maxima as fractions of the storm's extent.
    pub wind_radius: f32,
    pub outer_radius: f32,
    pub winding: f32,
    pub bands: f32,
    pub shear: f32,
    pub heading: f32,
    pub seed: f32,
}

impl Tropical {
    pub(super) fn evolve(age: f32, landfall: f32, draw: impl Fn(i32) -> f32) -> Self {
        // Correlated ranges for compact, annular, banded, broad, sheared
        // and dense central overcast systems. Each storm varies within them.
        let (eye, shield, bands, shear, potential) = match (draw(6) * 6.) as u32 {
            0 => (0.024, 0.235, 0.68, 0.12, 1.0),
            1 => (0.084, 0.404, 0.25, 0.05, 1.0),
            2 => (0.042, 0.255, 1.00, 0.26, 0.94),
            3 => (0.067, 0.365, 0.83, 0.41, 0.82),
            4 => (0.047, 0.187, 0.79, 0.78, 0.57),
            _ => (0.039, 0.465, 0.61, 0.13, 1.0),
        };
        let seed = draw(7) * TAU;
        let peak = 0.38 + 0.15 * draw(8);
        let decay = peak + 0.13 + 0.12 * draw(9);
        // Only time over water contributes to growth or eyewall contraction.
        // An early landfall must not strengthen an immature vortex inland.
        let fed_age = age.min(landfall);
        let organization = smooth(fed_age, 0.03, peak);
        let inland = smooth(age - landfall, 0., 0.24);
        let weakening = 1. - (1. - inland) * (1. - smooth(age, decay, 0.97));
        let maximum = (potential * (0.92 + 0.17 * draw(10))).min(1.);
        // A secondary eyewall can contract around a strong, persistent core.
        let progress = if maximum > 0.90 && draw(11) < 0.45 {
            (fed_age - peak) / (decay - peak)
        } else {
            0.
        };
        let replaced = smooth(progress, 0.38, 0.80);
        let double_wall = smooth(progress, 0.05, 0.38) * (1. - smooth(progress, 0.50, 0.82));
        let replacement = double_wall * (1. - inland);
        let intensity = maximum
            * (0.09 + 0.91 * organization)
            * (1. - 0.94 * weakening)
            * (1. - 0.14 * double_wall);
        let eye_radius =
            eye * (0.78 + 0.42 * draw(12)) * (1.35 - 0.35 * organization + 0.58 * replaced);
        let wind_radius = eye_radius + 0.037 + 0.105 * (1. - smooth(intensity, 0.42, 0.78));
        let outer_radius = wind_radius + 0.125 * (1. - smooth(progress, 0.15, 0.80));
        let stage = if age >= 0.90 || weakening > 0.80 {
            Stage::Remnant
        } else if age >= decay || age >= landfall {
            Stage::Weakening
        } else if age < 0.09 {
            Stage::Disturbance
        } else if intensity < 0.32 {
            Stage::Depression
        } else if intensity < 0.58 {
            Stage::Storm
        } else if age < peak {
            Stage::Intensifying
        } else if replacement > 0.12 {
            Stage::Replacement
        } else {
            Stage::Mature
        };
        Self {
            stage,
            intensity,
            eye_radius,
            wind_radius,
            outer_radius,
            opening: smooth(intensity, 0.60, 0.88) * (1. - 0.32 * double_wall),
            shield: shield
                * (0.80 + 0.39 * draw(13))
                * (0.52 + 0.48 * organization)
                * (1. - 0.5 * weakening),
            replacement,
            winding: (2.9 + 3.7 * draw(14)) * (0.36 + 0.64 * intensity),
            bands: bands * (0.82 + 0.28 * draw(15)),
            shear: (shear * (0.72 + 0.53 * draw(16)) + 0.52 * (1. - intensity) + 0.32 * weakening)
                .min(1.),
            heading: TAU * draw(17) + 0.58 * (age * 6. + seed).sin(),
            seed,
        }
    }

    /// Surface rain is concentrated in the eyewall and embedded convection.
    /// The upper-level cloud canopy can extend well beyond this rain field.
    pub(super) fn sample(self, r: f32, a: f32, phase: f32) -> (f32, f32, bool) {
        let downshear = (a - self.heading).cos();
        let twist = a + self.winding * (1. + 3.8 * r).ln() - phase;
        // Shear can carry the rain shield away from the low-level centre.
        // Strong, well-aligned storms have little displacement.
        let stretched =
            r * (1. - self.shear * (0.35 * downshear + 0.17 * (2. * a - self.seed).cos()));
        let shift = self.shield * self.shear * (1. - self.opening);
        let d = (stretched * stretched + shift * shift - 2. * stretched * shift * downshear)
            .max(0.)
            .sqrt();
        let cells = (3. * twist + self.seed + 2. * r).sin() * 0.21
            + (5. * twist - 7. * r - self.seed).cos() * 0.14;
        let band = smooth(
            0.34 * twist.cos()
                + 0.36 * (2. * twist + self.seed).sin()
                + cells
                + 0.21 * (4. * twist + self.seed + 6. * r).cos(),
            -0.48,
            0.84,
        );
        let core = 1. - smooth(d, self.shield * 0.28, self.shield * 1.28);
        let convective =
            (0.22 + self.bands * (0.64 * band + cells * 0.36) + self.shear * 0.30 * downshear)
                .clamp(0.04, 0.92);
        let rmw = self.wind_radius;
        let wall = 1. - smooth((r - rmw).abs(), 0.012, 0.058);
        let outer = self.replacement * (1. - smooth((r - self.outer_radius).abs(), 0.014, 0.048));
        let eye = self.opening * (1. - smooth(r, self.eye_radius * 0.75, self.eye_radius + 0.022));
        let central = core * (0.75 + 0.17 * cells - 0.36 * self.replacement);
        let rain = (central + (1. - core) * convective)
            .max(wall * self.opening)
            .max(outer);
        let wind =
            smooth(r, self.eye_radius * 0.52 * self.opening, rmw) * (rmw / r.max(rmw)).sqrt();
        let gust = (wind * (1. - 0.19 * self.replacement)).max(outer * 0.92);
        (
            rain * (1. - eye),
            34. * gust * self.intensity * (1. + 0.13 * self.shear * downshear),
            eye > 0.75,
        )
    }
}
