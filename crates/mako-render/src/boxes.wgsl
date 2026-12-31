struct Frame {
    view_proj: mat4x4<f32>,
    origin: vec4<f32>,
};

struct Fog {
    color_end: vec4<f32>,
    eye_start: vec4<f32>,
    hit: vec4<f32>,
    edge: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> fog: Fog;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) near: vec3<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) rel: vec3<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = frame.view_proj * vec4<f32>(v.pos - frame.origin.xyz, 1.0);
    if any(v.near != v.pos) {
        let near = frame.view_proj * vec4<f32>(v.near - frame.origin.xyz, 1.0);
        out.clip.z = near.z / near.w * out.clip.w;
    }
    out.color = v.color;
    out.rel = v.pos - frame.origin.xyz - fog.eye_start.xyz;
    return out;
}

fn fog_factor(distance: f32) -> f32 {
    if fog.eye_start.w < 0.0 {
        return 1.0 - exp(-fog.color_end.w * distance);
    }
    return clamp(
        (distance - fog.eye_start.w) / (fog.color_end.w - fog.eye_start.w),
        0.0,
        1.0,
    );
}

// 1.21.11 has two fogs, the air's (or water's) by distance and the one that hides the edge of the
// loaded world, and draws the thicker. `fog.edge` holds the second one; 1.8.9 leaves it at zero.
fn fog_at(rel: vec3<f32>) -> f32 {
    if fog.edge.z < 0.5 {
        return fog_factor(length(rel));
    }
    let air = (length(rel) - fog.eye_start.w) / (fog.color_end.w - fog.eye_start.w);
    let across = max(length(rel.xz), abs(rel.y));
    let far = (across - fog.edge.x) / (fog.edge.y - fog.edge.x);
    return clamp(max(air, far), 0.0, 1.0);
}

@fragment
fn fs_main(v: VertexOut) -> @location(0) vec4<f32> {
    let f = fog_at(v.rel);
    return vec4<f32>(mix(v.color.rgb, fog.color_end.rgb, f), v.color.a);
}
