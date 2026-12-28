@group(0) @binding(0) var source: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

// Past the edge of the window the picture goes on as it ends: an entity cut off there has no rim.
fn at(pixel: vec4<f32>, x: i32, y: i32) -> vec4<f32> {
    let last = vec2<i32>(textureDimensions(source)) - 1;
    let place = clamp(vec2<i32>(pixel.xy) + vec2<i32>(x, y), vec2<i32>(0), last);
    return textureLoad(source, place, 0);
}

@fragment
fn fs_rim(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let here = at(pixel, 0, 0);
    let left = at(pixel, -1, 0);
    let right = at(pixel, 1, 0);
    let up = at(pixel, 0, -1);
    let down = at(pixel, 0, 1);
    let rim = abs(vec4<f32>(left.a, right.a, up.a, down.a) - here.a);
    let color = (here.rgb + left.rgb + right.rgb + up.rgb + down.rgb) / 5.0;
    return vec4<f32>(color, min(rim.x + rim.y + rim.z + rim.w, 1.0));
}

fn smear(sum: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(sum.rgb / 5.0, min(sum.a * 0.5, 1.0));
}

@fragment
fn fs_across(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return smear(
        at(pixel, -2, 0) + at(pixel, -1, 0) + at(pixel, 0, 0) + at(pixel, 1, 0) + at(pixel, 2, 0)
    );
}

@fragment
fn fs_down(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return smear(
        at(pixel, 0, -2) + at(pixel, 0, -1) + at(pixel, 0, 0) + at(pixel, 0, 1) + at(pixel, 0, 2)
    );
}
