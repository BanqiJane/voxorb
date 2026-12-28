#import bevy_pbr::forward_io::VertexOutput

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    // Camera-facing quads use the same soft footprint at different aspect
    // ratios for round snowflakes, elongated streaks and fine bolt segments.
    let edge = smoothstep(0.25, 1.05, dot(in.uv, in.uv));
    return vec4<f32>(in.color.rgb, in.color.a * (1.0 - edge));
}
