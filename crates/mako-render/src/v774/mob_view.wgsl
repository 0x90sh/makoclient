// What a spectator sees through the eyes of a creeper, a spider or an enderman. Every number is
// measured from pictures of the real client (`1.21.11-spectator-views`, oracle run 52336245214).

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
// The scene with a narrow and with a wide blur, for the spider.
@group(0) @binding(2) var narrow: texture_2d<f32>;
@group(0) @binding(3) var wide: texture_2d<f32>;

const NARROW: i32 = 7;
const WIDE: i32 = 15;

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
}

// The mean of the pixels up to `radius` away on both sides; past the edge the last one counts on.
fn mean(at: vec4<f32>, direction: vec2<i32>, radius: i32) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(scene)) - 1;
    let middle = vec2<i32>(at.xy);
    var sum = vec3<f32>(0.0);
    for (var i = -radius; i <= radius; i = i + 1) {
        let pixel = clamp(middle + direction * i, vec2<i32>(0), last);
        sum = sum + textureLoad(scene, pixel, 0).rgb;
    }
    return vec4<f32>(sum / f32(2 * radius + 1), 1.0);
}

@fragment
fn narrow_across(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return mean(at, vec2<i32>(1, 0), NARROW);
}

@fragment
fn narrow_down(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return mean(at, vec2<i32>(0, 1), NARROW);
}

@fragment
fn wide_across(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return mean(at, vec2<i32>(1, 0), WIDE);
}

@fragment
fn wide_down(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return mean(at, vec2<i32>(0, 1), WIDE);
}

// Shades of green in 14 steps on blocks of 4 x 4 pixels, counted from the lower left corner. A block
// has the colour of its lower left pixel.
@fragment
fn creeper(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let height = i32(textureDimensions(scene).y);
    let pixel = vec2<i32>(at.xy);
    let up = height - 1 - pixel.y;
    let block = vec2<i32>(pixel.x - pixel.x % 4, height - 1 - (up - up % 4));
    let light = dot(textureLoad(scene, block, 0).rgb, vec3<f32>(0.3, 0.59, 0.11)) * 340.0;
    return vec4<f32>(0.0, min(floor(light / 16.0) * 19.2 / 255.0, 1.0), 0.0, 1.0);
}

@fragment
fn enderman(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let color = textureLoad(scene, vec2<i32>(at.xy), 0).rgb;
    return vec4<f32>(0.8 - 0.6 * color, 1.0);
}

// How much of a copy shows at `at`, a place along one side of it: nothing at `ends`, all of it
// `soft` further in.
fn shown(at: f32, ends: vec2<f32>, soft: vec2<f32>) -> f32 {
    return saturate(min((at - ends.x) / soft.x, (ends.y - at) / soft.y));
}

// `place` is the place in the picture that a pixel of the copy shows, from 0 to 1.
fn lay(under: vec3<f32>, copy: vec3<f32>, place: vec2<f32>, ends: vec2<f32>, soft: vec2<f32>) -> vec3<f32> {
    let part = shown(place.x, ends, soft) * shown(place.y, vec2<f32>(0.0, 1.0), vec2<f32>(0.1));
    return mix(under, copy, part);
}

fn blurred(place: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(narrow, linear_sampler, place, 0.0).rgb;
}

// The scene once more, sharp and flat, in the middle, over two copies side by side at the top, over
// one turned copy in each upper corner, over the scene itself with a wide blur.
@fragment
fn spider(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = at.xy / vec2<f32>(textureDimensions(scene)) - 0.5;
    var color = textureLoad(wide, vec2<i32>(at.xy), 0).rgb;

    var place = vec2<f32>(1.665 * (p.x - p.y) + 0.5618, 2.97 * (p.x + p.y) + 2.5002);
    color = lay(color, blurred(place), place, vec2<f32>(0.21, 0.79), vec2<f32>(0.1));
    place = vec2<f32>(1.665 * (p.x + p.y) + 0.4499, 2.97 * (p.y - p.x) + 2.48);
    color = lay(color, blurred(place), place, vec2<f32>(0.21, 0.79), vec2<f32>(0.1));

    place = 2.35 * p + vec2<f32>(0.7898, 1.1153);
    color = lay(color, blurred(place), place, vec2<f32>(0.0, 1.0), vec2<f32>(0.3));
    place = 2.35 * p + vec2<f32>(0.2101, 1.1152);
    color = lay(color, blurred(place), place, vec2<f32>(0.0, 1.0), vec2<f32>(0.3));

    place = vec2<f32>(p.x / 0.8 + 0.5, p.y / 0.5 + 0.099);
    let sharp = textureSampleLevel(scene, linear_sampler, place, 0.0).rgb;
    color = lay(color, sharp, place, vec2<f32>(0.0, 1.0), vec2<f32>(0.1));
    return vec4<f32>(color * vec3<f32>(1.0, 0.8, 0.8), 1.0);
}
