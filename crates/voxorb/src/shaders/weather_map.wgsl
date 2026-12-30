#import voxorb::clouds::{CloudField, weather, density}

struct Chart {
    field: CloudField,
    // Angular width, ground span, radar flag, aspect.
    view: vec4<f32>,
}
@group(2) @binding(0) var<uniform> u: Chart;
@group(2) @binding(1) var noise_volume: texture_3d<f32>;
@group(2) @binding(2) var noise_sampler: sampler;
@group(2) @binding(3) var terrain: texture_2d<f32>;
@group(2) @binding(4) var map_sampler: sampler;
@group(2) @binding(5) var readings: texture_2d<f32>;

struct Vertex {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn vertex(@location(0) p: vec3<f32>) -> Vertex {
    var out: Vertex;
    out.clip = vec4<f32>(p.xy, 0.5, 1.0);
    out.uv = p.xy * vec2<f32>(0.5, -0.5) + 0.5;
    return out;
}

// End samples in the survey represent the map edges, not texel corners.
fn grid(tex: texture_2d<f32>, uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    return textureSampleLevel(tex, map_sampler, (uv * (size - 1.0) + 0.5) / size, 0.0);
}

fn echo(intensity: f32, snow: bool) -> vec3<f32> {
    if snow {
        let low = mix(vec3<f32>(0.54,0.90,1.0), vec3<f32>(0.53,0.57,1.0), smoothstep(0.07,0.48,intensity));
        return mix(low,vec3<f32>(0.89,0.38,1.0),smoothstep(0.48,0.97,intensity));
    }
    let low = mix(vec3<f32>(0.08,0.67,0.64),vec3<f32>(0.36,0.92,0.40),smoothstep(0.06,0.42,intensity));
    let mid = mix(low,vec3<f32>(1.0,0.81,0.18),smoothstep(0.42,0.71,intensity));
    return mix(mid,vec3<f32>(1.0,0.27,0.22),smoothstep(0.71,0.97,intensity));
}

@fragment
fn fragment(in: Vertex) -> @location(0) vec4<f32> {
    let land = grid(terrain,in.uv);
    // Regional rain, snow, overcast and storm strengths, from the simulation.
    let obs = grid(readings,in.uv);
    let d = (in.uv - 0.5) * vec2<f32>(1.0, 1.0/u.view.w) * u.view.x;
    let angle = length(d);
    let offset = d * sin(angle) / max(angle,0.000001);
    let n = u.field.basis * vec3<f32>(offset.x, cos(angle), offset.y);
    let land_mask = smoothstep(0.28,0.58,land.a);
    let coast = 4.0*land_mask*(1.0-land_mask);
    let sea = mix(vec3<f32>(0.035,0.16,0.32),vec3<f32>(0.08,0.40,0.54),land.g);
    var rgb = mix(sea,land.rgb * vec3<f32>(0.83,0.93,0.87),land_mask);
    // Mesoscale texture from the same advected banks as the visible clouds.
    // Modulate radar returns inside a wet cell only. Neither the cloud mask
    // nor a snow-covered surface can generate precipitation on its own.
    let range = select(u.view.y*0.10, 3000.0, u.view.z>0.5);
    let banks = weather(n,range,u.field,noise_volume,noise_sampler);
    let billows = textureSampleLevel(noise_volume,noise_sampler,
        n*(u.field.shell.x/1720.0) + banks.warp + u.field.seed_cover.xyz,0.0).rg;
    let structure = smoothstep(0.29,0.70,banks.banks + dot(billows-0.5,vec2<f32>(0.37,0.22)));
    if u.view.z > 0.5 {
        // Keep dry terrain visible behind sparse echoes.
        rgb = mix(vec3<f32>(0.034,0.104,0.18), vec3<f32>(0.12,0.21,0.28),land_mask)
            + 0.17*land.rgb + coast*vec3<f32>(0.07,0.15,0.17);
        // Recover the small calm eye within the coarser forecast grid.
        let strength = mix(obs.r + obs.g,banks.cyclone.y,smoothstep(0.85,1.0,banks.cyclone.x));
        if strength > 0.04 {
            // Thick upper cloud is nearly opaque even between rain cells.
            // Retain small-scale returns there without filling in a dry eye.
            let cells = clamp(0.72 + 0.27*banks.cyclone.z + 0.65*(banks.cyclone.w-0.81)
                              + dot(billows-0.5,vec2<f32>(1.1,0.63)),0.32,1.28);
            let natural = mix(0.21+0.86*structure,cells,banks.tropical_weight);
            let backscatter = mix(natural,1.0,u.field.weather.w);
            let signal = strength*backscatter;
            let rain = echo(signal,obs.g>obs.r);
            rgb = mix(rgb,rain,smoothstep(0.02,0.38,signal)*0.89);
        }
    } else if u.field.seed_cover.w>0.0 {
        // Use the same advected field and resolution-dependent regional banks
        // as the orbital view, sampled vertically with fixed daylight.
        let region = banks;
        let p = n * u.field.shell.x;
        let up = n * u.field.shell.y;
        let low = density(p + up*0.29,0.29,region,u.field,noise_volume,noise_sampler,false);
        let mid = density(p + up*0.54,0.54,region,u.field,noise_volume,noise_sampler,false);
        let high = density(p + up*0.78,0.78,region,u.field,noise_volume,noise_sampler,false);
        let veil = region.moisture*smoothstep(0.44,0.63,region.banks)*0.38;
        let sheet = obs.b * (0.10 + 0.88*structure);
        let cover = max(sheet,1.0-exp(-1.48*(low+mid+high)-veil));
        let light = 0.64 + 0.14*mid + 0.12*high + 0.08*obs.a + 0.14*structure;
        let white = min(vec3<f32>(1.0),vec3<f32>(light,light+0.035,light+0.09));
        let ground = rgb;
        rgb = mix(ground,white,cover);
        if region.tropical_weight > 0.0 {
            let swirl = region.cyclone;
            let top = min(vec3<f32>(1.0),vec3<f32>(swirl.w) * vec3<f32>(0.99,1.0,1.025));
            rgb = mix(rgb,mix(ground,top,swirl.z),smoothstep(0.0,0.90,region.tropical_weight));
        }
    }
    return vec4<f32>(pow(clamp(rgb,vec3<f32>(0.),vec3<f32>(1.)),vec3<f32>(2.2)),1.0);
}
