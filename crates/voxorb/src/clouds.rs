#![allow(dead_code)] // Bevy 0.15 ShaderType generates unused layout check functions.
//! A body-fixed, wind-advected density field shared by the surface, the
//! atmosphere shell and both shadow receivers. All distances are in blocks.
use crate::state::{GameSession, GameSettings};
use crate::weather::{cyclones, Regime};
use bevy::{
    asset::load_internal_asset,
    image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::{
        render_asset::RenderAssetUsages,
        render_resource::{Extent3d, ShaderType, TextureDimension, TextureFormat, TextureUsages},
    },
};
use voxorb_core::{
    eclipse::Vec3d,
    galaxy::CelestialBody,
    noise::{hash3, hash3_u32},
    planet_frame::{smooth_band, surface_frame, SURFACE_DATUM},
    voyage::GraphicsQuality,
};

const FIELD: Handle<Shader> = Handle::weak_from_u128(0x518f_c891_91fa_4750_a150_e22f_7398_2cc0);

pub struct CloudPlugin;

#[derive(Resource)]
pub struct CloudImages {
    pub noise: Handle<Image>,
    pub view: Handle<Image>,
    pub shadow: Handle<Image>,
}

/// During ascent both projections can sample the same cloud render. Once
/// in space the orbital camera supplies the close planet's orientation.
#[derive(Resource, Default)]
pub struct OrbitalClouds {
    pub view: Option<(CloudField, Vec4, Vec4)>,
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OrbitViewSync;

impl Plugin for CloudPlugin {
    fn build(&self, app: &mut App) {
        load_internal_asset!(app, FIELD, "shaders/clouds.wgsl", Shader::from_wgsl);
        let mut frame = Image::new_fill(
            Extent3d::default(),
            TextureDimension::D2,
            &[0; 4],
            TextureFormat::bevy_default(),
            RenderAssetUsages::default(),
        );
        frame.texture_descriptor.usage |= TextureUsages::RENDER_ATTACHMENT;
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let noise = images.add(noise_volume());
        let view = images.add(frame.clone());
        frame.resize(Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 1,
        });
        let shadow = images.add(frame);
        app.insert_resource(CloudImages {
            noise,
            view,
            shadow,
        })
        .init_resource::<OrbitalClouds>();
    }
}

/// Project sunlight onto a local square at the cloud base. The same map
/// serves opaque terrain, foliage and water, including distant tiles.
#[derive(Clone, Copy, Default)]
pub struct CloudProjection {
    pub anchor: Vec4,
    pub slope: Vec4,
}

impl CloudProjection {
    pub fn new(s: &GameSession, settings: &GameSettings) -> Self {
        let air = s.current_body.config.atmosphere;
        let sun = vec3(s.sun_dir);
        if !settings.sun_shadows
            || !s.weather.regime.enabled
            || sun.y <= 0.02
            || !air.has_atmosphere
            || !air.has_clouds
            || air.cloud_cover <= 0.
        {
            return Self::default();
        }
        let radius = (settings.distant_distance * voxorb_core::terrain_common::CHUNK) as f32;
        let slope = sun.xz() / sun.y.max(0.065);
        let deck = s.weather.regime.deck();
        Self {
            anchor: Vec4::new(s.player.x, deck.x, s.player.z, radius.max(384.)),
            slope: Vec4::new(slope.x, slope.y, deck.y, 1. - s.eclipse_coverage as f32),
        }
    }
}

pub struct CloudQuality {
    pub resolution_percent: u32,
    pub steps: u32,
    pub light_steps: u32,
    pub shadow_steps: u32,
}

pub fn quality(level: GraphicsQuality) -> CloudQuality {
    let (resolution_percent, steps, light_steps, shadow_steps) = match level {
        GraphicsQuality::Low => (25, 8, 0, 1),
        GraphicsQuality::Medium => (40, 16, 1, 2),
        GraphicsQuality::High => (60, 28, 2, 4),
    };
    CloudQuality {
        resolution_percent,
        steps,
        light_steps,
        shadow_steps,
    }
}

#[derive(ShaderType, Debug, Default, Clone, Copy, PartialEq)]
pub struct CloudField {
    pub basis: Mat3,
    pub seed_cover: Vec4,
    pub weather: Vec4,
    pub genera: Vec4,
    pub shell: Vec4,
    pub samples: Vec4,
    pub climate: Vec4,
    pub centers: [Vec4; cyclones::COUNT],
    pub spin: [Vec4; cyclones::COUNT],
    pub core: [Vec4; 2],
    pub pattern: [Vec4; 2],
    pub wind_radii: Vec4,
}

fn vec3(v: Vec3d) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

impl CloudField {
    pub fn surface(s: &GameSession, settings: &GameSettings) -> Self {
        let body = &s.current_body;
        let f = surface_frame(
            s.player.x as f64,
            s.player.z as f64,
            body.size_blocks as f64,
            None,
        );
        let eye = s.player.eye_y();
        let mut field = Self::new(body, settings, s.simulation_seconds, eye, s.weather.regime);
        field.set_cyclones(
            &s.cyclone_basins
                .at(body, s.simulation_seconds, s.weather_mode),
        );
        field.genera.w = s.weather.flash;
        // Match the longitude scale of terrain.wgsl. When the terrain bends
        // into the globe the view rays themselves are already in that frame.
        let cos_lat = f.east.x * f.normal.y - f.east.y * f.normal.x;
        let flat = 1. - smooth_band(eye, 215., 299.);
        let scale = 1. + (2. * cos_lat - 1.) * flat * smooth_band(cos_lat, 0.5, 0.6);
        field.basis *= Mat3::from_cols(vec3(f.east) * scale as f32, vec3(f.normal), vec3(f.south));
        field
    }

    // Pack centres in the same wind-advected frame as cloud noise, before
    // the caller composes the surface or weather chart basis.
    pub fn set_cyclones(&mut self, storms: &cyclones::Cyclones) {
        for (i, storm) in storms.iter().enumerate() {
            self.centers[i] = (self.basis * storm.center).extend(storm.radius);
            let p = storm.structure;
            self.spin[i] = Vec4::new(storm.strength, storm.phase, storm.center.z.signum(), p.seed);
            if i < self.core.len() {
                self.core[i] = Vec4::new(p.eye_radius, p.opening, p.shield, p.replacement);
                self.pattern[i] = Vec4::new(p.winding, p.bands, p.shear, p.heading);
                self.wind_radii[2 * i] = p.wind_radius;
                self.wind_radii[2 * i + 1] = p.outer_radius;
            }
        }
    }

    pub fn new(
        body: &CelestialBody,
        settings: &GameSettings,
        time: f64,
        altitude: f64,
        regime: Regime,
    ) -> Self {
        let air = body.config.atmosphere;
        if !regime.enabled {
            return Self::default();
        }
        let deck = regime.deck();
        let preset = quality(settings.quality);
        let radius = body.size_blocks as f64 / std::f64::consts::PI;
        // The same rotation works across longitude wrap and at both poles.
        let wind = Regime::wind(body, time);
        let offset = |i| hash3(i, 21, 4, body.seed) as f32;
        // Fade unresolved local billows into planetary weather systems.
        let distant = smooth_band(altitude, 650., 4800.) as f32;
        let steps = (preset.steps as f32).lerp(3. + preset.light_steps as f32, distant);
        Self {
            basis: wind,
            seed_cover: Vec4::new(offset(0), offset(1), offset(2), air.cloud_cover as f32),
            weather: Vec4::new(
                regime.phases.x,
                regime.phases.y,
                altitude as f32 - deck.x,
                regime.forced as u8 as f32,
            ),
            genera: Vec4::new(
                regime.from as u8 as f32,
                regime.to as u8 as f32,
                regime.blend,
                0.,
            ),
            shell: Vec4::new(
                radius as f32 + deck.x - SURFACE_DATUM as f32,
                deck.y,
                0.074 * air.strength() as f32 * deck.z,
                distant,
            ),
            samples: Vec4::new(
                steps.round(),
                preset.light_steps as f32,
                if settings.sun_shadows {
                    preset.shadow_steps as f32
                } else {
                    0.
                },
                settings.brightness,
            ),
            climate: Vec4::new(regime.maritime as u8 as f32, 0., 0., 0.),
            centers: default(),
            spin: default(),
            core: default(),
            pattern: default(),
            wind_radii: default(),
        }
    }
}

// Bake periodic value noise and cellular distance together. Trilinear GPU
// lookups replace dozens of lattice hashes at every ray and light sample.
fn noise_cell(p: Vec3, period: i32) -> Vec2 {
    let cell = p.floor().as_ivec3();
    let f = p - cell.as_vec3();
    let u = f * f * (3. - 2. * f);
    let mut value = 0.;
    let mut nearest = 1.0_f32;
    for i in 0..8 {
        let corner = IVec3::new(i & 1, (i >> 1) & 1, i >> 2);
        let q = (cell + corner) % period;
        let bits = hash3_u32(q.x, q.y, q.z, period);
        let random = |shift: u32| ((bits >> shift) & 255) as f32 / 255.;
        let c = corner.as_vec3();
        let weights = Vec3::ONE - (u - c).abs();
        value += weights.x * weights.y * weights.z * random(24);
        let jitter = Vec3::new(random(0), random(8), random(16)) - Vec3::splat(0.5);
        nearest = nearest.min((f - c - 0.55 * jitter).length_squared());
    }
    Vec2::new(value, 1. - nearest.sqrt())
}

fn noise_volume() -> Image {
    const N: u32 = 64;
    let mut bytes = Vec::with_capacity((N * N * N * 2) as usize);
    for z in 0..N {
        for y in 0..N {
            for x in 0..N {
                let p = UVec3::new(x, y, z).as_vec3() / N as f32;
                let v = noise_cell(p * 4., 4) * 0.55
                    + noise_cell(p * 8., 8) * 0.28
                    + noise_cell(p * 16., 16) * 0.17;
                bytes.extend([(255. * v.x) as u8, (255. * v.y) as u8]);
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: N,
        },
        TextureDimension::D3,
        bytes,
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxorb_core::galaxy::Galaxy;

    #[test]
    fn presets_change_sampling_without_moving_clouds() {
        let galaxy = Galaxy::new(12345);
        let body = galaxy
            .home_system()
            .find_body(&galaxy.home_planet_id)
            .unwrap();
        let mut settings = GameSettings::default();
        let at = |time| Regime::at(body, time, Vec3::Y, default());
        let [low, medium, high] = [
            GraphicsQuality::Low,
            GraphicsQuality::Medium,
            GraphicsQuality::High,
        ]
        .map(|level| {
            settings.apply_quality(level);
            CloudField::new(body, &settings, 123., 180., at(123.))
        });
        assert!(low.samples.x < medium.samples.x && medium.samples.x < high.samples.x);
        assert_eq!(low.samples.z, 0.);
        assert!(medium.samples.z > 0. && high.samples.z > medium.samples.z);
        assert_eq!(low.seed_cover, high.seed_cover);
        assert_eq!(low.basis, high.basis);
        assert_eq!(low.weather, high.weather);
        let orbit = CloudField::new(body, &settings, 123., 5000., at(123.));
        assert_eq!(orbit.basis, high.basis);
        assert_eq!(orbit.weather.xy(), high.weather.xy());
        assert_ne!(
            orbit.weather.xy(),
            CloudField::new(body, &settings, 213., 5000., at(213.))
                .weather
                .xy()
        );
        assert_eq!(orbit.shell.w, 1.);
        assert!(orbit.samples.x < high.samples.x);
        assert_ne!(
            orbit.basis,
            CloudField::new(body, &settings, 137., 5000., at(137.)).basis
        );
        let mut clear = body.clone();
        clear.config.atmosphere.has_clouds = false;
        assert_eq!(
            CloudField::new(
                &clear,
                &settings,
                123.,
                180.,
                Regime::at(&clear, 123., Vec3::Y, default())
            ),
            CloudField::default()
        );
    }
}
