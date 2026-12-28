struct Frame {
    view_proj: mat4x4<f32>,
    origin: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var crack_texture: texture_2d_array<f32>;
@group(0) @binding(2) var crack_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) layer: u32,
};

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) layer: u32,
) -> VertexOut {
    var out: VertexOut;
    out.position = frame.view_proj * vec4<f32>(position - frame.origin.xyz, 1.0);
    out.uv = uv;
    out.layer = layer;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(crack_texture, crack_sampler, in.uv, in.layer, 0.0);
    if texel.a * 0.5 <= 0.1 {
        discard;
    }
    return vec4<f32>(texel.rgb, 1.0);
}
