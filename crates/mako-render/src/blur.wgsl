@group(0) @binding(0) var background: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

struct Look {
    radius: f32,
    saturation: f32,
    brightness: f32,
    // How many entries of `taps` are used after the first; 0 is the five tap look.
    pairs: u32,
    // Half of the smooth look's kernel (`BlurLook::taps`): the distance from the middle in pixels
    // of the half-size pictures in x, the weight in y. The first is the middle itself.
    taps: array<vec4<f32>, 10>,
}
@group(0) @binding(2) var<uniform> look: Look;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> VertexOutput {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return VertexOutput(vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0), uv);
}

// The pictures have one mip level. Reads that name it need no derivatives, so FXC keeps the loop
// below instead of trying to unroll it.
fn fetch(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(background, linear_sampler, uv, 0.0).rgb;
}

fn five_taps(uv: vec2<f32>, direction: vec2<f32>) -> vec3<f32> {
    let near = direction * 1.384615;
    let far = direction * 3.230769;
    return fetch(uv) * 0.227027
        + (fetch(uv + near) + fetch(uv - near)) * 0.316216
        + (fetch(uv + far) + fetch(uv - far)) * 0.070270;
}

// `texel` is one pixel of the half-size picture.
fn gauss(uv: vec2<f32>, texel: vec2<f32>) -> vec3<f32> {
    var sum = fetch(uv) * look.taps[0].y;
    for (var i = 1u; i <= look.pairs; i = i + 1u) {
        let tap = look.taps[i];
        let offset = texel * tap.x;
        sum = sum + (fetch(uv + offset) + fetch(uv - offset)) * tap.y;
    }
    return sum;
}

// Reads the full-size scene for the five tap look, the scene at half size for the smooth one.
@fragment
fn horizontal(input: VertexOutput) -> @location(0) vec4<f32> {
    let texel = vec2<f32>(1.0 / f32(textureDimensions(background).x), 0.0);
    if (look.pairs > 0u) {
        return vec4<f32>(gauss(input.uv, texel), 1.0);
    }
    return vec4<f32>(five_taps(input.uv, texel * (2.4 * look.radius)), 1.0);
}

@fragment
fn vertical(input: VertexOutput) -> @location(0) vec4<f32> {
    let texel = vec2<f32>(0.0, 1.0 / f32(textureDimensions(background).y));
    var color: vec3<f32>;
    if (look.pairs > 0u) {
        color = gauss(input.uv, texel);
    } else {
        color = five_taps(input.uv, texel * (1.2 * look.radius));
    }
    let gray = dot(color, vec3<f32>(0.2126, 0.7152, 0.0722));
    let shaded = mix(vec3<f32>(gray), color, look.saturation) * look.brightness;
    return vec4<f32>(saturate(shaded), 1.0);
}

@fragment
fn vertical_plain(input: VertexOutput) -> @location(0) vec4<f32> {
    let step = 1.2 / f32(textureDimensions(background).y);
    return vec4<f32>(five_taps(input.uv, vec2<f32>(0.0, step)), 1.0);
}

@fragment
fn copy(input: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(fetch(input.uv), 1.0);
}
