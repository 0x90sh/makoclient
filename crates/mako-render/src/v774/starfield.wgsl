struct Layer {
    across: vec4<f32>,
    down: vec4<f32>,
    tint: vec4<f32>,
};

struct Starfield {
    layers: array<Layer, 16>,
    ground: vec4<f32>,
};

@group(0) @binding(0) var<uniform> field: Starfield;
@group(0) @binding(1) var stars: texture_2d<f32>;
@group(0) @binding(2) var ground: texture_2d<f32>;
@group(0) @binding(3) var texels: sampler;

/// `at` is the place on the screen, from the bottom left corner.
fn starfield(at: vec2<f32>, count: u32) -> vec3<f32> {
    var sum = textureSampleLevel(ground, texels, at, 0.0).rgb * field.ground.rgb;
    for (var i = 0u; i < count; i++) {
        let layer = field.layers[i];
        let uv = vec2<f32>(dot(layer.across.xy, at) + layer.across.z, dot(layer.down.xy, at) + layer.down.z);
        sum += textureSampleLevel(stars, texels, uv, 0.0).rgb * layer.tint.rgb;
    }
    return sum;
}

struct View {
    view_proj: mat4x4<f32>,
    origin: vec4<f32>,
    fog_color_end: vec4<f32>,
    fog_eye_start: vec4<f32>,
};

@group(1) @binding(0) var<uniform> view: View;

struct Surface {
    @builtin(position) clip: vec4<f32>,
    @location(0) screen: vec3<f32>,
    @location(1) rel: vec3<f32>,
    @location(2) @interpolate(flat) count: u32,
};

@vertex
fn vs_surface(@location(0) pos: vec3<f32>, @location(1) count: u32) -> Surface {
    let near = pos - view.origin.xyz;
    let clip = view.view_proj * vec4<f32>(near, 1.0);
    return Surface(clip, clip.xyw, near - view.fog_eye_start.xyz, count);
}

@fragment
fn fs_surface(v: Surface) -> @location(0) vec4<f32> {
    let color = starfield(v.screen.xy / v.screen.z * 0.5 + 0.5, v.count);
    let distance = length(v.rel);
    let start = view.fog_eye_start.w;
    let end = view.fog_color_end.w;
    let linear = clamp((distance - start) / (end - start), 0.0, 1.0);
    let fog = select(linear, 1.0 - exp(-end * distance), start < 0.0);
    return vec4<f32>(mix(color, view.fog_color_end.rgb, fog), 1.0);
}

struct Backdrop {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,
};

@vertex
fn vs_backdrop(@builtin(vertex_index) index: u32) -> Backdrop {
    let at = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Backdrop(vec4<f32>(at * 2.0 - 1.0, 0.0, 1.0), at);
}

@fragment
fn fs_backdrop(v: Backdrop) -> @location(0) vec4<f32> {
    return vec4<f32>(starfield(v.at, 15u), 1.0);
}
