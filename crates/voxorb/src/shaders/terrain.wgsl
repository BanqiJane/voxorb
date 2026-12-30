#import bevy_pbr::{mesh_functions, view_transformations::position_world_to_clip}
#ifdef PREPASS_PIPELINE
#import bevy_pbr::prepass_io::{Vertex, VertexOutput}
#else
#import bevy_pbr::{
    fog::linear_fog,
    forward_io::{Vertex, VertexOutput, FragmentOutput},
    mesh_view_bindings::{view, fog},
    pbr_types::STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
}
#endif

struct TerrainParams {
    projection: vec4<f32>,
    lighting: vec4<f32>,
    sources: array<vec4<f32>, 5>,
    cloud_anchor: vec4<f32>,
    cloud_slope: vec4<f32>,
    wetness: vec4<f32>,
    mining: vec4<f32>,
}
@group(2) @binding(100) var<uniform> terrain: TerrainParams;
@group(2) @binding(101) var cloud_shadow: texture_2d<f32>;
@group(2) @binding(102) var cloud_sampler: sampler;
@group(2) @binding(103) var cracks: texture_2d<f32>;

// Longitude spans 2 pi, latitude spans pi. Project relative to the camera's
// tangent plane to avoid subtracting two planet-sized world coordinates.
fn project_surface(p: vec3<f32>) -> vec3<f32> {
    let t = terrain.projection;
    if t.w == 0.0 { return p; }
    let offset = p.xz - t.xy;
    let lat = t.y / t.z;
    let r = t.z + p.y - terrain.lighting.y;
    // The globe's eastward scale is 2*cos(lat). Below one it pulls
    // culled chunks into view, then reverses winding past a pole. Keep
    // the local grid there and bend only its height onto the sphere.
    let d2 = dot(offset, offset);
    let drop = d2 / (r + sqrt(max(0.0, r*r - d2)));
    let local = vec3<f32>(p.x, p.y - drop, p.z);
    let globe = smoothstep(0.5, 0.6, cos(lat));
    if globe == 0.0 { return mix(p, local, t.w); }

    let delta = offset / t.z;
    let lon = delta.x * 2.0;
    let clat = cos(lat + delta.y);
    let shift = (cos(lon) - 1.0) * clat;
    let curved = vec3<f32>(t.x + r * sin(lon) * clat,
        p.y + r * (cos(delta.y) - 1.0 + shift * cos(lat)),
        t.y + r * (sin(delta.y) - shift * sin(lat)));
    return mix(p, mix(local, curved, globe), t.w);
}

@vertex
fn vertex(v: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let model = mesh_functions::get_world_from_local(v.instance_index);
    let pos = mesh_functions::mesh_position_local_to_world(model, vec4<f32>(v.position, 1.0));
    out.world_position = vec4<f32>(project_surface(pos.xyz), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
#ifdef DEPTH_CLAMP_ORTHO
    out.clip_position_unclamped = out.position;
    out.position.z = min(out.position.z, 1.0);
#endif
#ifndef PREPASS_PIPELINE
    out.world_normal = normalize((model * vec4<f32>(v.normal, 0.0)).xyz);
    if terrain.mining.w > 0.0 {
        // Test unprojected vertices, before the surface curves at altitude.
        // The spare homogeneous component interpolates the face mask. Only
        // triangles with all three vertices inside get the full effect.
        let d = pos.xyz - terrain.mining.xyz;
        let inside = all(abs(d) <= vec3<f32>(0.5));
        let opposite = dot(d, v.normal) <= -0.5 && any(abs(d.xz) >= vec2<f32>(0.5));
        out.world_position.w = select(1.0, 0.0, inside && !opposite);
    }
#endif
#ifdef VERTEX_OUTPUT_INSTANCE_INDEX
    out.instance_index = v.instance_index;
#endif
#ifdef VERTEX_UVS_A
    out.uv = v.uv;
#endif
#ifdef VERTEX_UVS_B
    out.uv_b = v.uv_b;
#endif
#ifdef VERTEX_COLORS
    out.color = v.color;
#endif
    return out;
}

#ifndef PREPASS_PIPELINE
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> FragmentOutput {
    var surface = in;
    surface.world_position.w = 1.0;
    var pbr = pbr_input_from_standard_material(surface, front);
    pbr.material.base_color = alpha_discard(pbr.material, pbr.material.base_color);
    if terrain.wetness.x > 0.0 && in.world_normal.y > 0.0 && in.uv_b.y <= 1.0 {
        // A purely visual film on sky-exposed surfaces. No block edits.
        let wet = terrain.wetness.x * smoothstep(0.76, 1.0, in.uv_b.x)
            * (1.0 - smoothstep(terrain.wetness.z, terrain.wetness.z + 6.0, in.world_position.y));
        let dry = pbr.material.base_color;
        let film = mix(dry.rgb * 0.72, vec3<f32>(0.79, 0.86, 0.94), terrain.wetness.y);
        pbr.material.base_color = vec4<f32>(mix(dry.rgb, film, wet * dry.a), dry.a);
        pbr.material.perceptual_roughness = mix(pbr.material.perceptual_roughness, 0.28, wet * (1.0 - terrain.wetness.y));
    }
    let base = pbr.material.base_color.rgb;
    let solar = apply_pbr_lighting(pbr);
    let sky = max(0.055, in.uv_b.x);
    var block = in.uv_b.y;
    let self_lit = block > 1.001;
    for (var i = 0; i < i32(terrain.lighting.z); i++) {
        let src = terrain.sources[i];
        let delta = src.xyz - in.world_position.xyz;
        let distance = length(delta);
        let incidence = max(0.0, dot(delta, in.world_normal) / max(0.01, distance));
        let light = max(0.0, src.w - distance * 1.24) / 15.0;
        block = max(block, light * (0.72 + 0.28 * incidence));
    }
    // Texture alpha still controls cutouts and water. Light is added in
    // linear space before fog and tone mapping, independent of exposure.
    var local = vec3<f32>(1.0, 0.57, 0.23) * block * block * block * 1.18;
    if self_lit { local = vec3<f32>(1.65, 1.36, 1.12) * (block - 1.0); }
    var shade = 1.0;
    if sky > 0.06 && terrain.cloud_anchor.w > 0.0 {
        let relative = in.world_position.xyz - terrain.cloud_anchor.xyz;
        let slope = terrain.cloud_slope;
        let uv = (relative.xz - relative.y * slope.xy) / terrain.cloud_anchor.w;
        let strength = (1.0 - smoothstep(0.82, 1.0, max(abs(uv.x), abs(uv.y))))
            * (1.0 - smoothstep(0.0, slope.z, relative.y)) * slope.w;
        let visibility = textureSampleLevel(cloud_shadow, cloud_sampler, uv * 0.5 + 0.5, 0.0).r;
        shade = mix(1.0, visibility, strength);
    }
    var lit = vec4<f32>(solar.rgb * sky * shade + base * local * terrain.lighting.x, solar.a);
    if in.world_position.w < 0.00001 {
        // The block and leaf sheets both use a 16 x 16 grid. Sampling in
        // face UVs keeps cracks attached to steps, slabs and cutout shapes.
        let size = f32(textureDimensions(cracks).x);
        let pixel = floor(fract(in.uv * 16.0) * size);
        let row = (terrain.mining.w - 1.0) * size;
        let shade = textureLoad(cracks, vec2<i32>(pixel + vec2<f32>(0.0, row)), 0).r;
        lit = vec4<f32>(lit.rgb * (shade * (255.0 / 192.0)), lit.a);
    }
    let underground = terrain.lighting.w;
    if underground > 0.0 {
        // Chunks extend all the way down. Fade towards the square footprint's
        // edges without hiding deep shafts and lava directly below the camera.
        let d = abs(in.world_position.xyz - view.world_position.xyz);
        let distance = mix(length(d), max(d.x, d.z), underground);
        lit = linear_fog(fog, lit, distance, vec3<f32>(0.0));
        pbr.material.flags &= ~STANDARD_MATERIAL_FLAGS_FOG_ENABLED_BIT;
    }
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr, lit);
    return out;
}
#endif
