struct Flash {
    corners: array<vec4<f32>, 4>,
    strength: vec4<f32>,
};

@group(0) @binding(0) var<uniform> flash: Flash;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var texels: sampler;

const SKY_DEPTH: f32 = 0.9999995;

struct Glow {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Glow {
    let at = flash.corners[index];
    let uv = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    return Glow(vec4<f32>(at.xy, at.w * SKY_DEPTH, at.w), uv);
}

@fragment
fn fs_main(v: Glow) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSampleLevel(picture, texels, v.uv, 0.0).rgb * flash.strength.x, 0.0);
}
