#import bevy_pbr::mesh_functions::{get_world_from_local, mesh_position_local_to_world}
#import bevy_pbr::view_transformations::position_world_to_clip
#import bevy_pbr::mesh_view_bindings::view
#import voxorb::clouds::{CloudField, march_clouds, cloud_light}

struct AtmosphereUniforms {
    // xyz = linear air_color, w = density
    air_color_density: vec4<f32>,
    // xyz = normalized world-space sunlight direction, w = sun_visibility (1 - eclipse)
    sunlight_visibility: vec4<f32>,
    // x = solid_radius, y = outer_radius, z = scale_height, w = inside_atmosphere (0 or 1)
    radii_scale_inside: vec4<f32>,
    // xyz = planet center in camera-relative space, w = blocks per rendered unit
    planet_center_scale: vec4<f32>,
    clouds: CloudField,
};

@group(2) @binding(0) var<uniform> u: AtmosphereUniforms;
@group(2) @binding(1) var cloud_noise: texture_3d<f32>;
@group(2) @binding(2) var cloud_sampler: sampler;
@group(2) @binding(3) var cloud_view: texture_2d<f32>;
@group(2) @binding(4) var view_sampler: sampler;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) shell_point: vec3<f32>,
};

@vertex
fn vertex(v: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = get_world_from_local(v.instance_index);
    let world_pos = mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    out.shell_point = world_pos.xyz;
    out.clip_position = position_world_to_clip(world_pos.xyz);
    return out;
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> @location(0) vec4<f32> {
    let inside = u.radii_scale_inside.w > 0.5;
    if is_front == inside {
        discard;
    }

    let cam_pos = view.world_position.xyz;
    let planet_center = u.planet_center_scale.xyz;
    let solid_r = u.radii_scale_inside.x;
    let outer_r = u.radii_scale_inside.y;
    let scale_h = max(u.radii_scale_inside.z, 1e-4);
    let density = u.air_color_density.w;
    let sunlight = normalize(u.sunlight_visibility.xyz);
    let sun_vis = u.sunlight_visibility.w;

    let eye = cam_pos - planet_center;
    let ray = normalize(in.shell_point - cam_pos);
    let projected = dot(ray, eye);
    let tangent = cross(eye, ray);
    let closest_sq = dot(tangent, tangent);
    // Integrate only the optically relevant path. The display shell may
    // be enlarged by an order of magnitude for distant planets.
    let air_r = min(outer_r, solid_r + scale_h * 8.0);
    let air_span = air_r * air_r - closest_sq;
    if air_span <= 0.0 {
        discard;
    }

    let sqrt_air = sqrt(air_span);
    let entry = max(0.0, -projected - sqrt_air);
    var exit_t = -projected + sqrt_air;
    let ground_span = solid_r * solid_r - closest_sq;
    if ground_span > 0.0 {
        let ground = -projected - sqrt(ground_span);
        if ground > 0.0 {
            exit_t = min(exit_t, ground);
        }
    }
    if exit_t <= entry {
        discard;
    }

    // 6-sample exponential optical depth integration along the view ray through the atmosphere shell
    let step_len = (exit_t - entry) / 6.0;
    var optical_depth = 0.0;
    var sun_weighted_depth = 0.0;
    for (var i = 0; i < 6; i = i + 1) {
        let pt = eye + ray * (entry + (f32(i) + 0.5) * step_len);
        let alt = max(0.0, length(pt) - solid_r);
        let d = exp(-alt / scale_h);
        let day_sample = smoothstep(-0.30, 0.25, dot(normalize(pt), sunlight)) * sun_vis;
        optical_depth += d;
        sun_weighted_depth += d * day_sample;
    }

    let day = sun_weighted_depth / max(0.001, optical_depth);
    let lens = mix(0.68, 1.0, smoothstep(0.42, 0.98, closest_sq / max(solid_r * solid_r, 1e-4)));
    let alpha = (1.0 - exp(-lens * density * optical_depth * step_len / scale_h))
        * mix(0.12, 1.0, day);

    let sun_glow = pow(max(0.0, dot(ray, sunlight)), 5.0) * sun_vis;
    var air = mix(u.air_color_density.xyz * 0.24, u.air_color_density.xyz, day);
    let warm_sunset = vec3<f32>(1.0, 0.64, 0.36);
    air = mix(air, warm_sunset, sun_glow * day * 0.24);

    // Cloud tops sit above most of the lower atmosphere. Composite the
    // upper haze in front and the remaining scattering behind the volume.
    let scale = u.planet_center_scale.w;
    var cloud = vec4<f32>(0.0);
    if u.clouds.seed_cover.w > 0.0 {
        if u.clouds.shell.w < 1.0 {
            let uv = in.clip_position.xy / view.viewport.zw;
            cloud = cloud_light(cloud_view, view_sampler, uv);
        } else {
            cloud = march_clouds(u.clouds, eye * scale, ray, sunlight, sun_vis,
                in.clip_position.xy, exit_t * scale, cloud_noise, cloud_sampler);
        }
    }
    let opacity = alpha + cloud.a * (1.0 - alpha);
    if opacity < 0.002 { discard; }
    let haze = mix(0.22, 0.76, smoothstep(0.85, 1.0, closest_sq / (solid_r * solid_r)));
    let color = air * (opacity - cloud.a) + mix(cloud.rgb, air * cloud.a, alpha * haze);
    return vec4<f32>(color / opacity, opacity);
}
