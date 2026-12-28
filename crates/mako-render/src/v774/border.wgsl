struct View {
    view_proj: mat4x4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var texels: sampler;

struct Wall {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@location(0) at: vec3<f32>, @location(1) uv: vec2<f32>) -> Wall {
    return Wall(view.view_proj * vec4<f32>(at, 1.0), uv);
}

// Added onto what is behind the wall, without fog or light.
@fragment
fn fs_main(v: Wall) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(picture, texels, v.uv, 0.0);
    return vec4<f32>(texel.rgb * texel.a * view.color.rgb, 0.0);
}
