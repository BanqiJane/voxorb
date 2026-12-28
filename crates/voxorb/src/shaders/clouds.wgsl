#define_import_path voxorb::clouds

struct CloudField {
    // Transform from the caller's axes to the rotating, wind-advected planet.
    basis: mat3x3<f32>,
    seed_cover: vec4<f32>,
    // Regional phases, observer height relative to cloud base, preview flag.
    weather: vec4<f32>,
    // CloudKind ids, blend between them, lightning intensity.
    genera: vec4<f32>,
    // Cloud base radius, thickness, extinction per block, orbital LOD.
    shell: vec4<f32>,
    // View, self-shadow and cast-shadow budgets, brightness.
    samples: vec4<f32>,
}

// Filter only the low-resolution premultiplied cloud light. Silhouettes,
// terrain depth and the horizon stay at the scene's native resolution.
fn cloud_light(tex: texture_2d<f32>, smp: sampler, uv: vec2<f32>) -> vec4<f32> {
    let d = vec2<f32>(0.54, 0.54) / vec2<f32>(textureDimensions(tex));
    let a = textureSampleLevel(tex, smp, uv + d, 0.0);
    let b = textureSampleLevel(tex, smp, uv - d, 0.0);
    let c = textureSampleLevel(tex, smp, uv + vec2<f32>(d.x, -d.y), 0.0);
    let e = textureSampleLevel(tex, smp, uv + vec2<f32>(-d.x, d.y), 0.0);
    return (a + b + c + e) * 0.25;
}

struct Weather {
    moisture: f32,
    banks: f32,
    local_weight: f32,
    warp: vec3<f32>,
}

// Fronts move over the sphere independently of the drift of individual
// clouds. A dry region has exactly zero density, even along grazing rays.
fn weather(n: vec3<f32>, distance: f32, field: CloudField, tex: texture_3d<f32>, smp: sampler) -> Weather {
    let uv = n * vec3<f32>(1.16, 1.16, 2.1) + field.seed_cover.xyz;
    let warp = textureSampleLevel(tex, smp, uv * 0.72, 0.0).rg - 0.5;
    let bend = sin(dot(n, vec3<f32>(2.3, 1.0, -3.0)) + field.weather.y);
    let phase = dot(n, vec3<f32>(4.4, -1.24, -4.8)) + 0.58 * bend;
    var result: Weather;
    result.moisture = max(field.weather.w, smoothstep(-0.72, 0.12, cos(phase + field.weather.x)));
    if result.moisture == 0.0 { return result; }

    // Separate the global cloud belts, kilometer-scale banks and local
    // billows. Filter by slant distance too: the limb is much farther away
    // than the point directly below a low-orbit observer.
    let front = uv + warp.xyx * 0.30;
    let large = textureSampleLevel(tex, smp, front, 0.0).rg;
    let fine = textureSampleLevel(tex, smp, front * 3.7, 0.0).rg;
    var belt = 0.68 * large.r + 0.21 * fine.r + 0.11 * fine.g;
    let far = max(field.shell.w, smoothstep(3200.0, 14000.0, distance));
    if far > 0.0 {
        let wisps = textureSampleLevel(tex, smp, front * 10.4, 0.0).rg;
        belt += far * dot(wisps - 0.5, vec2<f32>(0.12, 0.10));
    }
    result.banks = belt;
    if far < 1.0 {
        let bank_uv = n * (field.shell.x / 6200.0) + field.seed_cover.zxy + large.grg * 0.34;
        let bank = textureSampleLevel(tex, smp, bank_uv, 0.0).rg;
        let ridges = textureSampleLevel(tex, smp, bank_uv.zxy * 4.12 + bank.grg * 0.53, 0.0).rg;
        let folds = dot(ridges - 0.5, vec2<f32>(0.21, 0.15));
        result.banks += (1.0 - far) * (0.64 * (bank.r - belt) + 0.18 * (bank.g - 0.5) + folds);
        result.warp = (bank.rgr - 0.5) * 0.48;
    }
    result.local_weight = (1.0 - far) * (1.0 - smoothstep(480.0, 2800.0, distance));
    return result;
}

fn profile(shape: f32, h: f32, cover: f32) -> f32 {
    // A flatter base and a narrowing crown produce distinct cumulus towers.
    let edge = 0.641 - 0.15 * cover;
    let taper = 0.15 * (1.0 - smoothstep(0.0, 0.24, h)) + 0.18 * h * h;
    return smoothstep(edge - 0.045, edge + 0.11, shape - taper)
        * smoothstep(0.0, 0.12, h) * (1.0 - smoothstep(0.68, 1.0, h));
}

// These ids match weather::CloudKind. The cloud deck sets the physical
// depth and absorption; each genus has its own density within that deck.
const CIRRUS: u32 = 0u;
const CIRROCUMULUS: u32 = 1u;
const CIRROSTRATUS: u32 = 2u;
const ALTOCUMULUS: u32 = 3u;
const ALTOSTRATUS: u32 = 4u;
const NIMBOSTRATUS: u32 = 5u;
const STRATUS: u32 = 6u;
const STRATOCUMULUS: u32 = 7u;
const CUMULUS: u32 = 8u;
const CUMULONIMBUS: u32 = 9u;

fn amount(field: CloudField, kind: u32) -> f32 {
    return mix(select(0.0, 1.0, u32(field.genera.x) == kind),
               select(0.0, 1.0, u32(field.genera.y) == kind), field.genera.z);
}

fn form(kind: u32, h: f32, bank: f32, mass: vec2<f32>, billow: vec2<f32>,
        fine: f32, cover: f32) -> f32 {
    let slab = smoothstep(0.0, 0.20, h) * (1.0 - smoothstep(0.74, 1.0, h));
    let sheet = 0.62 * mass.r + 0.24 * bank + 0.14 * billow.r;
    let group = smoothstep(0.32, 0.58, sheet + 0.12 * (cover - 0.65));
    let lump = billow.g + 0.25 * (billow.r - 0.5);
    if kind == CIRRUS {
        let fibers = 0.50 * billow.r + 0.35 * mass.r + 0.15 * fine;
        return slab * smoothstep(0.46, 0.65, fibers + (bank - 0.5) * 0.32);
    }
    if kind == CIRROCUMULUS {
        return slab * group * smoothstep(0.51, 0.68, lump - abs(h - 0.45) * 0.18);
    }
    if kind == CIRROSTRATUS {
        return slab * clamp(0.30 + 1.3 * (sheet - 0.5) + 0.25 * (fine - 0.5), 0.07, 0.64);
    }
    if kind == ALTOCUMULUS {
        let cap = 0.48 * (h - 0.43) * (h - 0.43);
        return slab * group * smoothstep(0.425, 0.63, lump - cap + 0.14 * (mass.g - 0.5));
    }
    if kind == ALTOSTRATUS {
        return slab * clamp(0.39 + 1.35 * (sheet - 0.5), 0.13, 0.78);
    }
    if kind == NIMBOSTRATUS {
        let scud = smoothstep(0.0, 0.23, h + 0.42 * (lump - 0.5));
        return slab * scud * (0.50 + 0.42 * sheet + 0.18 * (fine - 0.5));
    }
    if kind == STRATUS {
        return slab * smoothstep(0.15, 0.62, sheet + 0.11 * (mass.g - 0.5));
    }
    if kind == STRATOCUMULUS {
        // Let broad banks open gaps between clusters of shallow, joined
        // cells. A plane wave here makes parallel rows all the way to the limb.
        let cells = sheet + 0.48 * (lump - 0.5) + 0.12 * (fine - 0.5);
        let cap = 0.46 * (h - 0.36) * (h - 0.36);
        let edge = 0.63 - 0.10 * cover;
        return slab * smoothstep(edge - 0.05, edge + 0.06, cells - cap);
    }
    let body = 0.58 * mass.r + 0.16 * mass.g + 0.13 + 0.64 * (bank - 0.5)
        + dot(billow - 0.5, vec2<f32>(0.10, 0.24)) + (fine - 0.5) * 0.10;
    if kind == CUMULONIMBUS {
        // Dark inflow base, narrow updraft, then an outflow anvil.
        let base = (1.0 - smoothstep(0.12, 0.35, h)) * (0.14 + 0.52 * group);
        let tower = smoothstep(0.52, 0.63, body - 0.058 * h);
        let anvil = smoothstep(0.70, 0.84, h) * smoothstep(0.41, 0.58, sheet);
        return max(max(base, tower), anvil) * smoothstep(0.0, 0.07, h)
            * (1.0 - smoothstep(0.90, 1.0, h));
    }
    return profile(body, h, cover);
}

// Blend densities, keeping both noise scales fixed. Interpolating scale at
// planet-sized coordinates would sweep thousands of cells across the sky.
fn genus_density(kind: u32, uv: vec3<f32>, mass: vec2<f32>, h: f32,
        bank: f32, cover: f32, tex: texture_3d<f32>, smp: sampler, detailed: bool) -> f32 {
    let fiber = select(select(0.0, 0.48, kind == CIRROSTRATUS), 1.0, kind == CIRRUS);
    var frequency = 4.15;
    if kind == CIRROCUMULUS { frequency = 14.65; }
    if kind == ALTOCUMULUS { frequency = 7.15; }
    if kind == STRATOCUMULUS { frequency = 2.75; }
    let anvil = select(0.0, smoothstep(0.61, 0.93, h), kind == CUMULONIMBUS);
    let streak = vec3<f32>(0.24, 0.77, 4.2);
    let scale = mix(vec3<f32>(1.0), streak, fiber) * frequency;
    let detail_uv = uv * scale + mass.grg * (0.26 + 0.72 * fiber) + vec3<f32>(anvil * 0.46, 0.0, h * fiber * 0.09);
    let billow = textureSampleLevel(tex, smp, detail_uv, 0.0).rg;
    var fine = 0.5;
    if detailed {
        fine = textureSampleLevel(tex, smp, detail_uv * 2.96, 0.0).g;
    }
    return form(kind, h, bank, mass, billow, fine, cover);
}

fn density(p: vec3<f32>, h: f32, region: Weather, field: CloudField, tex: texture_3d<f32>, smp: sampler, detailed: bool) -> f32 {
    if h <= 0.0 || h >= 1.0 { return 0.0; }
    let cover = field.seed_cover.w * region.moisture;
    let distant = profile(region.banks, h, cover);
    if region.local_weight <= 0.0 { return region.moisture * distant; }
    let uv = p / 1024.0 + field.seed_cover.xyz + region.warp;
    let mass = textureSampleLevel(tex, smp, uv, 0.0).rg;
    let bank = region.banks + field.weather.w * 0.042;
    let erosion = detailed && field.samples.y > 0.0;
    var local = genus_density(u32(field.genera.x), uv, mass, h, bank, cover, tex, smp, erosion);
    if field.genera.z > 0.0 {
        let other = genus_density(u32(field.genera.y), uv, mass, h, bank, cover, tex, smp, erosion);
        local = mix(local, other, field.genera.z);
    }
    return region.moisture * mix(distant, local, region.local_weight);
}

// Approximate the optical depth towards the star, at the actual receiver
// height. Keep a diffuse floor so shadows don't extinguish ambient skylight.
fn cloud_shadow(field: CloudField, point: vec3<f32>, sun: vec3<f32>, eye_dir: vec3<f32>, tex: texture_3d<f32>, smp: sampler) -> f32 {
    let count = field.samples.z;
    if count < 1.0 || field.seed_cover.w <= 0.0 { return 1.0; }
    let p = field.basis * point;
    let light = field.basis * sun;
    let radius = length(point);
    let elevation = dot(point, sun) / radius;
    let start = max(0.0, radius - field.shell.x);
    if elevation <= 0.02 || start >= field.shell.y { return 1.0; }

    let dh = (field.shell.y - start) / count;
    let slope = max(0.065, elevation);
    let mid = point + sun * ((field.shell.x - radius + 0.45 * field.shell.y) / slope);
    let eye = eye_dir * (field.shell.x + field.weather.z);
    let region = weather(normalize(field.basis * mid), length(mid - eye), field, tex, smp);
    if region.moisture == 0.0 { return 1.0; }
    var optical = 0.0;
    for (var i = 0; i < i32(count); i++) {
        let y = start + (f32(i) + 0.42) * dh;
        let sample_pos = p + light * ((field.shell.x - radius + y) / slope);
        optical += density(sample_pos, y / field.shell.y, region, field, tex, smp, count >= 4.0);
    }
    let transmission = exp(-optical * dh * field.shell.z / max(0.35, slope));
    return 1.0 - (1.0 - transmission) * 0.52 * smoothstep(0.02, 0.26, elevation);
}

// Intersect the visible part of the spherical shell. Cross products retain
// precision for small, distant planets. An eye inside the layer starts at t=0.
fn cloud_span(eye: vec3<f32>, ray: vec3<f32>, shell: vec4<f32>) -> vec2<f32> {
    let b = dot(eye, ray);
    let tangent = cross(eye, ray);
    let d2 = dot(tangent, tangent);
    let top = shell.x + shell.y;
    let outer = top * top - d2;
    if outer <= 0.0 { return vec2<f32>(0.0); }
    let span = sqrt(outer);
    var entry = max(0.0, -b - span);
    var exit_t = -b + span;
    let inner = shell.x * shell.x - d2;
    if inner > 0.0 {
        let half_span = sqrt(inner);
        if dot(eye, eye) < shell.x * shell.x {
            if b < 0.0 { return vec2<f32>(0.0); }
            entry = -b + half_span;
        } else if b < 0.0 {
            exit_t = -b - half_span;
        }
    }
    return vec2<f32>(entry, exit_t);
}

// Front-to-back integration. Result is premultiplied linear RGB and opacity.
fn march_clouds(field: CloudField, origin: vec3<f32>, dir: vec3<f32>, sun: vec3<f32>,
    visibility: f32, pixel: vec2<f32>, range: f32, tex: texture_3d<f32>, smp: sampler) -> vec4<f32> {
    if field.seed_cover.w <= 0.0 { return vec4<f32>(0.0); }
    let span = cloud_span(origin, dir, field.shell);
    let end = min(min(span.y, range), span.x + 360.0);
    if end <= span.x { return vec4<f32>(0.0); }
    let start = origin + dir * span.x;
    let entry = field.basis * start;
    let ray = field.basis * dir;
    let light = field.basis * sun;
    let count = field.samples.x;
    let step_len = (end - span.x) / count;
    let region = weather(normalize(entry + ray * (0.5 * (end - span.x))), 0.5 * (span.x + end), field, tex, smp);
    if region.moisture == 0.0 { return vec4<f32>(0.0); }
    let mu = clamp(dot(sun, dir), 0.0, 1.0);
    let elevation = dot(normalize(start), sun);
    let daylight = smoothstep(-0.12, 0.28, elevation) * visibility;
    let warm = 1.0 - smoothstep(0.0, 0.40, elevation);
    let direct = mix(vec3<f32>(1.0, 0.97, 0.91), vec3<f32>(1.0, 0.40, 0.14), warm);
    // The 22 degree ice-crystal halo is visible through cirrostratus.
    let halo = amount(field, CIRROSTRATUS) * exp(-pow(abs(mu - 0.92718) / 0.009, 2.0));
    let phase = 0.72 + 0.36 * pow(mu, 8.0) + 1.55 * pow(mu, 80.0) + halo * 1.55;
    let storm = amount(field, NIMBOSTRATUS) + amount(field, CUMULONIMBUS);
    let layer = amount(field, ALTOSTRATUS) + amount(field, STRATUS);
    let jitter = fract(52.982 * fract(dot(pixel, vec2<f32>(0.06711, 0.00584)))) - 0.5;
    let offset = 0.5 + jitter * 0.36 * (1.0 - field.shell.w);
    var transmission = 1.0;
    var color = vec3<f32>(0.0);
    for (var i = 0; i < i32(count); i++) {
        let t = (f32(i) + offset) * step_len;
        let p = entry + ray * t;
        let h = (length(start + dir * t) - field.shell.x) / field.shell.y;
        let d = density(p, h, region, field, tex, smp, true);
        if d < 0.002 { continue; }

        var occlusion = d * (1.0 - h);
        if field.samples.y > 0.0 {
            let toward = p + light * 8.0;
            let a = density(toward, h + elevation * 8.0 / field.shell.y, region, field, tex, smp, false);
            occlusion = 0.36 * occlusion + 0.76 * a;
            if field.samples.y > 1.0 {
                let b = density(p + light * 19.0, h + elevation * 19.0 / field.shell.y, region, field, tex, smp, false);
                occlusion += 0.56 * b;
            }
        }
        let ambient = vec3<f32>(0.30, 0.39, 0.54) * (0.68 + 0.84 * h);
        let scattered = ambient + direct * phase * exp(-2.5 * occlusion);
        let shade = 1.0 - (0.68 * storm + 0.36 * layer) * (1.0 - h * h);
        let radiance = vec3<f32>(0.010, 0.016, 0.032) + daylight * scattered * field.samples.w * shade
            + vec3<f32>(0.29, 0.34, 0.55) * field.genera.w;
        let opacity = 1.0 - exp(-d * step_len * field.shell.z);
        color += transmission * opacity * radiance;
        transmission *= 1.0 - opacity;
        if transmission < 0.016 { break; }
    }
    // Only the surface camera has a short distance limit. Orbital rays
    // are clipped by the planet itself and get haze in the atmosphere pass.
    let haze = select(1.0 - smoothstep(0.27 * range, range, span.x), 1.0, field.shell.w >= 1.0);
    return vec4<f32>(color, 1.0 - transmission) * haze;
}
