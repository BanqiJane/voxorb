#import bevy_pbr::mesh_view_bindings::view
#import voxorb::clouds::{CloudField, cloud_shadow, march_clouds}

struct CloudView {
    field: CloudField,
    eye: vec4<f32>,
    sun: vec4<f32>,
}
@group(2) @binding(0) var<uniform> u: CloudView;
@group(2) @binding(1) var noise_volume: texture_3d<f32>;
@group(2) @binding(2) var noise_sampler: sampler;

struct CloudVertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) ray: vec3<f32>,
}

@vertex
fn vertex(@location(0) p: vec3<f32>) -> CloudVertex {
    var out: CloudVertex;
    out.clip = vec4<f32>(p.xy, 0.5, 1.0);
    let v = view.view_from_clip * vec4<f32>(p.xy, 1.0, 1.0);
    out.ray = (view.world_from_view * vec4<f32>(v.xyz, 0.0)).xyz;
    return out;
}

@fragment
fn fragment(in: CloudVertex) -> @location(0) vec4<f32> {
    // Negative w stores the half-width of the cloud shadow map in blocks.
    if u.eye.w < 0.0 {
        let xz = (in.clip.xy / view.viewport.zw * 2.0 - 1.0) * -u.eye.w;
        let p = vec3<f32>(xz.x, u.eye.y, xz.y);
        let shade = cloud_shadow(u.field, p, u.sun.xyz, vec3<f32>(0.0, 1.0, 0.0), noise_volume, noise_sampler);
        return vec4<f32>(vec3<f32>(shade), 1.0);
    }
    let ray = normalize(in.ray);
    return march_clouds(u.field, u.eye.xyz, ray, u.sun.xyz, u.sun.w,
        in.clip.xy, mix(930.0, 150000.0, u.eye.w), noise_volume, noise_sampler);
}
