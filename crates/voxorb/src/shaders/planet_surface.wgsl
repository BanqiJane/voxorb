#import bevy_pbr::mesh_functions::{get_world_from_local, mesh_position_local_to_clip}
#import voxorb::clouds::{CloudField, cloud_shadow}

struct PlanetUniforms {
    // xyz = linear air_color, w = air_strength
    air_color_strength: vec4<f32>,
    // xyz = sunlight in local body space (normalized), w = solid radius in blocks
    sunlight_radius: vec4<f32>,
    // xyz = eye_direction in local body space (normalized), w = map_seed
    eye_dir_seed: vec4<f32>,
    // xyz = linear sun_color, w = body_radius
    sun_color_radius: vec4<f32>,
    // xyz = linear eclipse_tint, w = sun_angular_radius
    eclipse_tint_sun_ang: vec4<f32>,
    // x = occluder_count, y = is_scorched, z = is_mineral, w = contrast_boost
    flags: vec4<f32>,
    detail: vec4<f32>,
    // xy = polar east axis or eye longitude, z = east scale adjustment, w = approach fade
    detail_grid: vec4<f32>,
    // Up to 5 celestial occluders in local body space: xyz = relative center, w = radius
    occluders: array<vec4<f32>, 5>,
    clouds: CloudField,
};

@group(2) @binding(0) var<uniform> u: PlanetUniforms;
@group(2) @binding(1) var surface_map: texture_2d<f32>;
@group(2) @binding(2) var surface_sampler: sampler;
@group(2) @binding(3) var detail_map: texture_2d<f32>;
@group(2) @binding(4) var polar_map: texture_2d<f32>;
@group(2) @binding(5) var cloud_noise: texture_3d<f32>;
@group(2) @binding(6) var cloud_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) sphere_point: vec3<f32>,
    @location(1) surface_uv: vec2<f32>,
};

@vertex
fn vertex(v: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(v.instance_index);
    out.clip_position = mesh_position_local_to_clip(world_from_local, vec4<f32>(v.position, 1.0));
    out.sphere_point = normalize(v.position);
    out.surface_uv = v.uv;
    return out;
}

fn hash3(value: vec3<f32>, map_seed: f32) -> f32 {
    var p = fract(value * 0.1031 + map_seed);
    p += dot(p, p.yzx + 31.32);
    return fract((p.x + p.y) * p.z);
}

fn noise3(p: vec3<f32>, map_seed: f32) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(
            mix(hash3(i + vec3<f32>(0.0, 0.0, 0.0), map_seed), hash3(i + vec3<f32>(1.0, 0.0, 0.0), map_seed), f.x),
            mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0), map_seed), hash3(i + vec3<f32>(1.0, 1.0, 0.0), map_seed), f.x),
            f.y,
        ),
        mix(
            mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0), map_seed), hash3(i + vec3<f32>(1.0, 0.0, 1.0), map_seed), f.x),
            mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0), map_seed), hash3(i + vec3<f32>(1.0, 1.0, 1.0), map_seed), f.x),
            f.y,
        ),
        f.z,
    );
}

fn disc_coverage(separation: f32, sun_r: f32, occ_r: f32) -> f32 {
    if occ_r <= 0.0 || sun_r <= 0.0 {
        return 0.0;
    }
    if separation >= sun_r + occ_r {
        return 0.0;
    }
    if occ_r >= sun_r && separation <= occ_r - sun_r {
        return 1.0;
    }
    if sun_r > occ_r && separation <= sun_r - occ_r {
        return (occ_r * occ_r) / (sun_r * sun_r);
    }
    let d = max(separation, 1e-5);
    let r1 = sun_r;
    let r2 = occ_r;
    let a1 = acos(clamp((d * d + r1 * r1 - r2 * r2) / (2.0 * d * r1), -1.0, 1.0));
    let a2 = acos(clamp((d * d + r2 * r2 - r1 * r1) / (2.0 * d * r2), -1.0, 1.0));
    let overlap = r1 * r1 * (a1 - sin(a1) * cos(a1)) + r2 * r2 * (a2 - sin(a2) * cos(a2));
    return clamp(overlap / (3.14159265359 * r1 * r1), 0.0, 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.sphere_point);
    let sunlight = normalize(u.sunlight_radius.xyz);
    let eye_dir = normalize(u.eye_dir_seed.xyz);
    let map_seed = u.eye_dir_seed.w;
    let body_radius = u.sun_color_radius.w;
    let sun_ang_r = max(u.eclipse_tint_sun_ang.w, 0.0001);
    let occ_count = i32(u.flags.x + 0.5);

    // Per-pixel real-time eclipse shadow cones from moons & host planet
    var coverage = 0.0;
    let surface_pt = n * body_radius;
    for (var i = 0; i < 5; i = i + 1) {
        if i >= occ_count {
            break;
        }
        let occ = u.occluders[i];
        let to_occ = occ.xyz - surface_pt;
        let dist = length(to_occ);
        if occ.w <= 0.0 || dist <= occ.w {
            continue;
        }
        let dir = to_occ / dist;
        let facing = dot(dir, sunlight);
        if facing <= 0.0 {
            continue;
        }
        let occ_ang_r = asin(clamp(occ.w / dist, 0.0, 1.0));
        let sep = acos(clamp(facing, -1.0, 1.0));
        let blocked = disc_coverage(sep, sun_ang_r, occ_ang_r);
        coverage = 1.0 - (1.0 - coverage) * (1.0 - blocked);
    }

    let direct = 1.0 - 0.985 * coverage;
    let direct_color = mix(u.sun_color_radius.xyz, u.eclipse_tint_sun_ang.xyz, coverage);

    // High-frequency 3D procedural surface detail (eliminates low-res blur and makes spin clearly visible)
    let d1 = noise3(n * 37.0 + vec3<f32>(2.0, 0.0, 5.0), map_seed);
    let d2 = noise3(n * 84.0 + vec3<f32>(-7.0, 11.0, 3.0), map_seed);
    let crater = noise3(n * 13.0 + vec3<f32>(4.5, -3.2, 8.1), map_seed);
    let detail = d1 * 0.68 + d2 * 0.32;
    let contrast = u.flags.w;
    // Body-fixed broad relief remains legible during rotation even on a
    // nearly monochrome moon. Fine texture is attached to the same frame.
    let relief = noise3(n * 5.4 + vec3<f32>(2.9, 7.3, 1.6), map_seed);
    let albedo_mod = 0.78 + 0.44 * detail + (0.42 + contrast * 0.48) * (relief - 0.5)
        + (0.18 + contrast * 0.36) * (crater - 0.5);
    var albedo = textureSample(surface_map, surface_sampler, in.surface_uv).rgb;
    // A square grid per pole keeps both texel axes finite as longitude
    // collapses. The two halves of polar_map correspond to -Z and +Z.
    if abs(n.z) > 0.89 {
        let uv = vec2<f32>(n.x * 0.5 + select(0.25, 0.75, n.z > 0.0), n.y + 0.5);
        let cap = textureSampleLevel(polar_map, surface_sampler, uv, 0.0).rgb;
        albedo = mix(albedo, cap, smoothstep(0.89, 0.94, abs(n.z)));
    }
    var ground = albedo * albedo_mod;

    // Negative scale denotes an orthographic detail patch in the near hemisphere.
    var local_weight = 0.0;
    var elevation = 0.0;
    if u.detail.w > 0.0 {
        var chart = in.surface_uv - u.detail.xy;
        if u.detail.z < 0.0 {
            chart = n.xy - u.detail.xy;
        } else {
            chart.x -= round(chart.x);
        }
        let offset = chart * abs(u.detail.z);
        local_weight = (1.0 - smoothstep(0.27, 0.49, length(offset))) * u.detail.w;
        var sample = textureSampleLevel(detail_map, surface_sampler, offset + 0.5, 0.0);
        let grid = u.detail_grid;
        if grid.w > 0.0 {
            // Resample about the observer, not the patch anchor (which jumps
            // when a new tile arrives). Cross-fade colors so a reflected
            // longitude never interpolates through a zero-width map.
            let east = in.surface_uv.x - grid.x;
            var shift = vec2<f32>(east - round(east), 0.0);
            if u.detail.z < 0.0 {
                shift = grid.xy * dot(n.xy - eye_dir.xy, grid.xy);
            }
            let aligned = (chart + shift * grid.z) * abs(u.detail.z);
            let voxel = textureSampleLevel(detail_map, surface_sampler, aligned + 0.5, 0.0);
            sample = mix(sample, voxel, grid.w * (1.0 - smoothstep(0.40, 0.49, length(aligned))));
        }
        ground = mix(ground, sample.rgb * albedo_mod, local_weight);
        elevation = sample.a * 255.0;
    }

    let shade = cloud_shadow(u.clouds, n * u.sunlight_radius.w, sunlight, eye_dir, cloud_noise, cloud_sampler);
    var day = smoothstep(-0.12, 0.82, dot(n, sunlight)) * direct * shade;
    if u.air_color_strength.w == 0.0 && u.detail.w > 0.0 {
        // A smooth sphere behind crisp voxels looks like a band of haze.
        // Shade the sampled slopes and continue relief beyond the local map
        // with body-fixed detail at the same scale.
        let p = n * u.sunlight_radius.w;
        let dx = dpdx(n) * u.sunlight_radius.w;
        let dy = dpdy(n) * u.sunlight_radius.w;
        let footprint = max(length(dx), length(dy));
        // Filter subpixel slopes at grazing angles. Blend gradients, so a
        // change of height datum cannot light up the edge of the patch.
        let hills = 64.0 * noise3(p / 44.0, map_seed);
        let rock = 10.0 * noise3(p / 9.0, map_seed);
        let grain = 2.1 * noise3(p / 1.8, map_seed);
        let h = vec4<f32>(hills, elevation, rock, grain);
        let weights = vec4<f32>(1.0 - local_weight, local_weight,
            1.0 - smoothstep(3.0, 12.0, footprint), 1.0 - smoothstep(0.6, 2.0, footprint));
        let normal = cross(dy + n * dot(dpdy(h), weights), dx + n * dot(dpdx(h), weights));
        let slope = normal * inverseSqrt(max(dot(normal, normal), 1e-12));
        let light = smoothstep(0.05, 0.95, dot(slope, sunlight));
        let resolved = 1.0 - smoothstep(14.0, 65.0, footprint);
        day *= mix(1.0, mix(0.66, 0.12 + 1.05 * light, resolved), u.detail.w);
        // Match the nearly neutral gravel and stone of the voxel atlas.
        ground = mix(ground, vec3<f32>(ground.g), 0.76 * u.flags.z * u.detail.w);
    }
    let rim = pow(1.0 - max(0.0, dot(n, eye_dir)), 3.8);
    var color = ground * (0.14 + 0.92 * day) * mix(vec3<f32>(1.0, 1.0, 1.0), direct_color, 0.24 * day);

    // Subtle volcanic glow on night side of scorched worlds
    if u.flags.y > 0.5 {
        let lava_mask = smoothstep(0.58, 0.86, ground.r - ground.b * 0.8);
        color += vec3<f32>(0.65, 0.14, 0.02) * lava_mask * (1.0 - day * 0.65);
    }

    // Atmospheric Fresnel rim glow
    color += u.air_color_strength.xyz * rim * (0.20 + 0.47 * day) * u.air_color_strength.w;

    return vec4<f32>(color, 1.0);
}
