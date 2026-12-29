struct Outline {
    view_proj: mat4x4<f32>,
    viewport: vec4<f32>,
    color: vec4<f32>,
    fill: vec4<f32>,
    boxes: array<vec4<f32>, 16>,
};

@group(0) @binding(0) var<uniform> outline: Outline;

const NEAR_W: f32 = 0.051;

fn corner(box_index: u32, index: u32) -> vec4<f32> {
    let lo = outline.boxes[box_index * 2u].xyz;
    let hi = outline.boxes[box_index * 2u + 1u].xyz;
    let pick = vec3<bool>((index & 1u) != 0u, (index & 2u) != 0u, (index & 4u) != 0u);
    return outline.view_proj * vec4<f32>(select(lo, hi, pick), 1.0);
}

fn edge_ends(edge: u32) -> vec2<u32> {
    let axis = edge / 4u;
    let rest = edge % 4u;
    let bit = 1u << axis;
    let low_bits = rest & ((bit) - 1u);
    let high_bits = (rest & ~((bit) - 1u)) << 1u;
    let start = low_bits | high_bits;
    return vec2<u32>(start, start | bit);
}

fn clip_to_near(p: vec4<f32>, q: vec4<f32>) -> vec4<f32> {
    if p.w >= NEAR_W {
        return p;
    }
    let t = (NEAR_W - p.w) / (q.w - p.w);
    return mix(p, q, t);
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> @builtin(position) vec4<f32> {
    let ends = edge_ends(index / 6u);
    return line(
        corner(instance, ends.x),
        corner(instance, ends.y),
        outline.viewport.z,
        index % 6u,
    );
}

struct Segment {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
};

@vertex
fn vs_segment(
    @builtin(vertex_index) vertex: u32,
    @location(0) start: vec3<f32>,
    @location(1) width: f32,
    @location(2) end: vec3<f32>,
    @location(3) color: vec4<f32>,
) -> Segment {
    var out: Segment;
    out.clip = line(
        outline.view_proj * vec4<f32>(start, 1.0),
        outline.view_proj * vec4<f32>(end, 1.0),
        width * select(max(outline.viewport.x / 1920.0, 1.0), 1.0, width > 2.5),
        vertex,
    );
    out.color = color;
    return out;
}

@fragment
fn fs_segment(in: Segment) -> @location(0) vec4<f32> {
    return in.color;
}

fn line(a0: vec4<f32>, b0: vec4<f32>, width: f32, vertex: u32) -> vec4<f32> {
    if a0.w < NEAR_W && b0.w < NEAR_W {
        return vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    let a = clip_to_near(a0, b0);
    let b = clip_to_near(b0, a0);
    let size = outline.viewport.xy;
    let along = (b.xy / b.w - a.xy / a.w) * size;
    var normal = vec2<f32>(0.0, 1.0);
    if dot(along, along) > 1e-12 {
        let d = normalize(along);
        normal = vec2<f32>(-d.y, d.x);
    }
    let far_end = vertex == 1u || vertex == 2u || vertex == 4u;
    let positive = vertex == 2u || vertex == 4u || vertex == 5u;
    var p = select(a, b, far_end);
    let side = select(-1.0, 1.0, positive);
    p = vec4<f32>(p.xy + normal * side * width / size * p.w, p.zw);
    return p;
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return outline.color;
}

@vertex
fn vs_face(@builtin(vertex_index) index: u32, @builtin(instance_index) instance: u32) -> @builtin(position) vec4<f32> {
    let face = index / 6u;
    let vertex = index % 6u;
    let axis = face / 2u;
    let side = face % 2u;
    let u = select(0u, 1u, vertex == 1u || vertex == 4u || vertex == 5u);
    let v = select(0u, 1u, vertex == 2u || vertex == 3u || vertex == 5u);
    let bits = (side << axis) | (u << ((axis + 1u) % 3u)) | (v << ((axis + 2u) % 3u));
    let p = corner(instance, bits);
    if p.w < NEAR_W {
        return vec4<f32>(2.0, 2.0, 2.0, 1.0);
    }
    return p;
}

@fragment
fn fs_fill() -> @location(0) vec4<f32> {
    return outline.fill;
}
