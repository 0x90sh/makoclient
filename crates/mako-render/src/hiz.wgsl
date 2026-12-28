@group(0) @binding(0) var depth: texture_depth_2d;
@group(0) @binding(1) var finer: texture_2d<f32>;
@group(0) @binding(2) var coarser: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var coarsest: texture_storage_2d<r32float, write>;

fn texel(at: vec2<i32>, top: vec2<i32>) -> vec2<i32> {
    return min(at, top);
}

// An odd finer size has one texel more than twice the coarser size; the last coarser texel also covers it.
fn reach(id: vec2<u32>, dims: vec2<u32>, top: vec2<i32>) -> vec2<i32> {
    let last = id == dims - vec2<u32>(1u);
    let odd = (top & vec2<i32>(1)) == vec2<i32>(0);
    return select(vec2<i32>(1), vec2<i32>(2), last & odd);
}

// The first level kept has a quarter of the depth buffer's size. Its texels cover those of a level
// of half the size, which is not kept: `last` is the last of them, `end` the last depth texel.
fn quarter_texel(id: vec2<u32>, dims: vec2<u32>) -> f32 {
    let size = textureDimensions(depth);
    let halved = max((size + vec2<u32>(1u)) / vec2<u32>(2u), vec2<u32>(1u));
    let inner = vec2<i32>(halved) - vec2<i32>(1);
    let top = vec2<i32>(size) - vec2<i32>(1);
    let last = texel(vec2<i32>(id) * 2 + reach(id, dims, inner), inner);
    let end = texel(last * 2 + reach(vec2<u32>(last), halved, top), top);
    let start = vec2<i32>(id) * 4;
    var d = 0.0;
    for (var y = start.y; y <= end.y; y++) {
        for (var x = start.x; x <= end.x; x++) {
            d = max(d, textureLoad(depth, vec2<i32>(x, y), 0));
        }
    }
    return d;
}

fn finer_texel(id: vec2<u32>, dims: vec2<u32>) -> f32 {
    let top = vec2<i32>(textureDimensions(finer)) - vec2<i32>(1);
    let base = vec2<i32>(id) * 2;
    let span = reach(id, dims, top);
    var d = 0.0;
    for (var y = 0; y <= span.y; y++) {
        for (var x = 0; x <= span.x; x++) {
            d = max(d, textureLoad(finer, texel(base + vec2<i32>(x, y), top), 0).r);
        }
    }
    return d;
}

// Each thread writes one texel of the coarsest level and the coarser texels it covers, so two
// levels need one dispatch and one barrier instead of two.
@compute @workgroup_size(8, 8)
fn pair_from_depth(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(coarsest);
    if any(id.xy >= dims) {
        return;
    }
    let inner = textureDimensions(coarser);
    let top = vec2<i32>(inner) - vec2<i32>(1);
    let base = vec2<i32>(id.xy) * 2;
    let span = reach(id.xy, dims, top);
    var d = 0.0;
    for (var y = 0; y <= span.y; y++) {
        for (var x = 0; x <= span.x; x++) {
            let at = texel(base + vec2<i32>(x, y), top);
            let c = quarter_texel(vec2<u32>(at), inner);
            textureStore(coarser, at, vec4<f32>(c, 0.0, 0.0, 0.0));
            d = max(d, c);
        }
    }
    textureStore(coarsest, vec2<i32>(id.xy), vec4<f32>(d, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(8, 8)
fn pair_from_finer(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(coarsest);
    if any(id.xy >= dims) {
        return;
    }
    let inner = textureDimensions(coarser);
    let top = vec2<i32>(inner) - vec2<i32>(1);
    let base = vec2<i32>(id.xy) * 2;
    let span = reach(id.xy, dims, top);
    var d = 0.0;
    for (var y = 0; y <= span.y; y++) {
        for (var x = 0; x <= span.x; x++) {
            let at = texel(base + vec2<i32>(x, y), top);
            let c = finer_texel(vec2<u32>(at), inner);
            textureStore(coarser, at, vec4<f32>(c, 0.0, 0.0, 0.0));
            d = max(d, c);
        }
    }
    textureStore(coarsest, vec2<i32>(id.xy), vec4<f32>(d, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(8, 8)
fn from_depth(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(coarser);
    if any(id.xy >= dims) {
        return;
    }
    let d = quarter_texel(id.xy, dims);
    textureStore(coarser, vec2<i32>(id.xy), vec4<f32>(d, 0.0, 0.0, 0.0));
}

@compute @workgroup_size(8, 8)
fn from_finer(@builtin(global_invocation_id) id: vec3<u32>) {
    let dims = textureDimensions(coarser);
    if any(id.xy >= dims) {
        return;
    }
    let top = vec2<i32>(textureDimensions(finer)) - vec2<i32>(1);
    let base = vec2<i32>(id.xy) * 2;
    let span = reach(id.xy, dims, top);
    var d = 0.0;
    for (var y = 0; y <= span.y; y++) {
        for (var x = 0; x <= span.x; x++) {
            d = max(d, textureLoad(finer, texel(base + vec2<i32>(x, y), top), 0).r);
        }
    }
    textureStore(coarser, vec2<i32>(id.xy), vec4<f32>(d, 0.0, 0.0, 0.0));
}
