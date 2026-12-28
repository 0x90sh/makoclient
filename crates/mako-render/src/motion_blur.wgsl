@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var history: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> keep: vec4<f32>;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

struct Blended {
    @location(0) shown: vec4<f32>,
    @location(1) stored: vec4<f32>,
}

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> VertexOutput {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return VertexOutput(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}

@fragment
fn blend(input: VertexOutput) -> Blended {
    let now = textureSampleLevel(scene, linear_sampler, input.uv, 0.0).rgb;
    let before = textureSampleLevel(history, linear_sampler, input.uv, 0.0).rgb;
    let mixed = vec4<f32>(mix(now, before, keep.x), 1.0);
    return Blended(mixed, mixed);
}
