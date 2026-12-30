#import bevy_pbr::mesh_view_bindings::view
#import voxorb::clouds::cloud_light
#ifdef DEPTH_PREPASS
#import bevy_pbr::{prepass_utils::prepass_depth, view_transformations::depth_ndc_to_view_z}
#endif

struct SkyUniforms {
    sky: vec4<f32>,
    sun: vec4<f32>,
    star: vec4<f32>,
    bodies: array<vec4<f32>, 5>,
    east: vec4<f32>,
    up: vec4<f32>,
    south: vec4<f32>,
    flags: vec4<f32>,
}
@group(2) @binding(0) var<uniform> u: SkyUniforms;
@group(2) @binding(1) var orbit: texture_2d<f32>;
@group(2) @binding(2) var orbit_sampler: sampler;
@group(2) @binding(3) var cloud_view: texture_2d<f32>;
struct SkyVertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) ray: vec3<f32>,
    @location(1) uv: vec2<f32>,
}

@vertex
fn vertex(@location(0) p: vec3<f32>) -> SkyVertex {
    var out: SkyVertex;
    // Reverse Z. The far triangle sits behind the opaque world, the near
    // triangle resolves the entire orbital scene after surface transparency.
    out.clip = vec4<f32>(p.xy, u.flags.x, 1.0);
    out.uv = p.xy * vec2<f32>(0.5, -0.5) + 0.5;
    let v = view.view_from_clip * vec4<f32>(p.xy, 1.0, 1.0);
    out.ray = (view.world_from_view * vec4<f32>(v.xyz, 0.0)).xyz;
    return out;
}

@fragment
fn fragment(in: SkyVertex) -> @location(0) vec4<f32> {
    let ray = normalize(in.ray);
    if u.flags.x > 0.5 {
        var cloud = vec4<f32>(0.0);
        let alt = view.world_position.y - u.flags.z;
        if u.flags.y > 0.0 && (alt >= 0.0 || ray.y > 0.0) {
            cloud = cloud_light(cloud_view, orbit_sampler, in.uv) * u.flags.y;
#ifdef DEPTH_PREPASS
            // Resolve edges at the terrain's full resolution. In the layer,
            // shorten the apparent cloud path for nearby blocks and peaks.
            let depth = prepass_depth(in.clip, 0u);
            if depth > 0.0 {
                let distance = -depth_ndc_to_view_z(depth) * length(in.ray);
                let dy = max(0.001, abs(ray.y));
                let start = max(0.0, max(-alt, alt - u.flags.w)) / dy;
                let through = select(alt, u.flags.w - alt, ray.y > 0.0) / dy;
                let span = clamp(through - start, 1.0, 110.0);
                cloud *= smoothstep(start, start + span, distance);
            }
#endif
        }
        // Reveal the limb and distant terrain first, nearby terrain last.
        let down = smoothstep(0.05, 0.85, -ray.y);
        var alpha = smoothstep(0.22 * down, 0.76 + 0.24 * down, u.sky.w);
#ifdef DEPTH_PREPASS
        if u.sky.z > 0.0 {
            // In vacuum the orbit image fills empty pixels. Opaque terrain
            // occludes it until the edge of the loaded horizontal footprint.
            alpha = u.sky.z;
            let depth = prepass_depth(in.clip, 0u);
            if depth > 0.0 {
                let radius = -depth_ndc_to_view_z(depth) * length(in.ray.xz);
                alpha *= smoothstep(u.sky.x, u.sky.y, radius);
            }
        }
#endif
        if alpha > 0.0 {
            let space = textureSampleLevel(orbit, orbit_sampler, in.uv, 0.0).rgb;
            cloud = mix(cloud, vec4<f32>(space, 1.0), alpha);
        }
        return vec4<f32>(cloud.rgb / max(0.001, cloud.a), cloud.a);
    }

    let skyline = smoothstep(u.flags.w - 0.003, u.flags.w + 0.003, ray.y);
    let air = u.flags.y;
    let haze = 1.0 - smoothstep(0.0, 0.60, ray.y);
    var color = u.sky.rgb * (1.0 - 0.24 * (1.0 - haze) * air);
    let stars = 1.0 - smoothstep(0.1, 0.58, air * u.star.w);
    if stars > 0.0 {
        let inertial = ray.x * u.east.xyz + ray.y * u.up.xyz + ray.z * u.south.xyz;
        let grid = inertial * 115.0;
        var h = fract(floor(grid) * vec3<f32>(0.103, 0.113, 0.137));
        h += dot(h, h.yzx + 33.33);
        let seed = fract((h.x + h.y) * h.z);
        let point = 1.0 - smoothstep(0.02, 0.24, length(fract(grid) - 0.5));
        color += vec3<f32>(0.72, 0.84, 1.0) * skyline * stars * point * smoothstep(0.965, 1.0, seed);
    }
    let star = normalize(u.sun.xyz);
    let sep = length(ray - star);
    let radius = u.sun.w;
    let edge = max(0.0002, fwidth(sep) * 0.6);
    let disc = 1.0 - smoothstep(radius - edge, radius + edge, sep);
    let sunlight = mix(u.star.rgb, vec3<f32>(1.0,0.39,0.12), haze * haze * air * 0.7);
    let halo = exp(-sep / (radius * 2.7 + 0.014));
    color += sunlight * halo * (0.30 + air * 0.65) * u.flags.z * skyline;
    color = mix(color, sunlight * 1.3 + vec3<f32>(0.34,0.34,0.30), disc * skyline);

    // Local moons and the parent planet obscure the sun along their actual
    // sight lines. The illuminated crescent faces the same star as the ground.
    for (var i = 0; i < 5; i++) {
        let body = u.bodies[i];
        if body.w <= 0.0 { break; }
        let d = dot(ray, body.xyz);
        let tangent = (ray * d - body.xyz) / body.w;
        let r2 = dot(tangent, tangent);
        if d > 0.0 && r2 <= 1.0 {
            let normal = tangent - ray * sqrt(1.0-r2);
            let lit = max(dot(normal, star), 0.0);
            let moon = vec3<f32>(0.014,0.018,0.030) + u.star.rgb * lit * 0.85;
            color = mix(color, moon + u.sky.rgb * air * 0.74, skyline);
        }
    }
    return vec4<f32>(color, 1.0 - u.sky.w);
}
