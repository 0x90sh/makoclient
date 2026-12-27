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
    fog_hit: vec4<f32>,
    fog_edge: vec4<f32>,
    look: mat4x4<f32>,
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
    // As `fog_at` in shader.wgsl; the fog here is always that of 1.21.11.
    let start = view.fog_eye_start.w;
    let air = (length(v.rel) - start) / (view.fog_color_end.w - start);
    let across = max(length(v.rel.xz), abs(v.rel.y));
    let far = (across - view.fog_edge.x) / (view.fog_edge.y - view.fog_edge.x);
    let fog = clamp(max(air, far), 0.0, 1.0);
    return vec4<f32>(mix(color, view.fog_color_end.rgb, fog), 1.0);
}

const SKY_DEPTH: f32 = 0.9999995;
// The End's sky is a cube around the eye: 16 repeats of the picture on each face, 40 of 255 bright.
const SKY_HALF_REPEATS: f32 = 8.0;
const SKY_BRIGHTNESS: f32 = 40.0 / 255.0;

struct Sky {
    @builtin(position) clip: vec4<f32>,
    @location(0) dir: vec3<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) index: u32) -> Sky {
    let at = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u)) * 2.0 - 1.0;
    return Sky(vec4<f32>(at, SKY_DEPTH, 1.0), (view.look * vec4<f32>(at, 1.0, 1.0)).xyz);
}

@fragment
fn fs_sky(v: Sky) -> @location(0) vec4<f32> {
    let d = v.dir;
    let a = abs(d);
    var uv: vec2<f32>;
    if a.y >= max(a.x, a.z) {
        uv = vec2<f32>(d.x, -d.z * sign(d.y)) / a.y;
    } else if a.z >= a.x {
        uv = vec2<f32>(d.x, d.y * sign(d.z)) / a.z;
    } else {
        uv = vec2<f32>(d.y * sign(d.x), d.z) / a.x;
    }
    let texel = textureSampleLevel(ground, texels, uv * SKY_HALF_REPEATS, 0.0);
    return vec4<f32>(texel.rgb * SKY_BRIGHTNESS, 1.0);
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
