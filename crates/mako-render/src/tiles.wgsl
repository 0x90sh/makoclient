struct Frame {
    view_proj: mat4x4<f32>,
    light: vec4<f32>,
    extra: vec4<f32>,
    origin: vec4<f32>,
};

struct Fog {
    color_end: vec4<f32>,
    eye_start: vec4<f32>,
    hit: vec4<f32>,
    edge: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var sheet: texture_2d<f32>;
@group(0) @binding(2) var sheet_sampler: sampler;
@group(0) @binding(3) var<uniform> fog: Fog;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) light: vec2<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) light: vec2<f32>,
    @location(3) rel: vec3<f32>,
};

struct BeamOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) light: vec2<f32>,
    @location(3) rel: vec3<f32>,
    // How far in front of the camera, along the way it looks.
    @location(4) depth: f32,
};

// `VertexOut` without `light`, which only the beams read in their pixels.
struct LitIn {
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(3) rel: vec3<f32>,
};

fn level_brightness(level: f32) -> f32 {
    let b = saturate(level);
    let ambient = frame.light.z;
    return (b / (4.0 - 3.0 * b)) * (1.0 - ambient) + ambient;
}

fn light_curve(level: f32) -> f32 {
    let b = saturate(level);
    return b / (4.0 - 3.0 * b);
}

/// The 1.21.11 light map, measured level by level on the real client (`1.21.11-light-map`): sky and
/// block light add up, the ambient light of the dimension takes its share, and night vision and the
/// brightness option lift all three channels by the factor of the largest one.
fn modern_lightmap(sky: f32, block: f32, flicker: f32) -> vec3<f32> {
    let blue = floor(frame.light.x / 4096.0);
    let green = frame.light.x - blue * 4096.0;
    let sky_color = vec3<f32>(frame.extra.w - 1.0, green / 2047.5, blue / 2047.5);
    let b = light_curve(block) * (flicker * 0.1 + 1.5);
    let torch = vec3<f32>(b, b * ((b * 0.6 + 0.4) * 0.6 + 0.4), b * (b * b * 0.6 + 0.4));
    let ambient = select(vec3<f32>(1.0), vec3<f32>(1.001, 1.132, 1.012), frame.extra.x > 0.5);
    // Below zero the lane carries the dimming of Darkness, which only a dimension without ambient
    // light has (`1.21.11-dimension-vision2`).
    var c = mix(torch + light_curve(sky) * sky_color, ambient, max(frame.light.z, 0.0));
    c = clamp(c * 0.96 + 0.03, vec3<f32>(0.0), vec3<f32>(1.0));
    c = mix(c, c / max(c.r, max(c.g, c.b)), frame.extra.y);
    c = max(c + min(frame.light.z, 0.0), vec3<f32>(0.0));
    let peak = max(c.r, max(c.g, c.b));
    if peak <= 0.0 {
        return vec3<f32>(0.0);
    }
    let dark = 1.0 - peak;
    c = mix(c, c * (1.0 - dark * dark * dark * dark) / peak, frame.light.y);
    return clamp(c * 0.96 + 0.03, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn lightmap(sky: f32, block: f32) -> vec3<f32> {
    if frame.extra.w > 0.0 {
        return modern_lightmap(sky, block, frame.extra.z);
    }
    let sun = frame.light.x;
    let s = level_brightness(sky) * (sun * 0.95 + 0.05);
    let b = level_brightness(block) * (frame.extra.z * 0.1 + 1.5);
    let s_rg = s * (sun * 0.65 + 0.35);
    let warm = vec3<f32>(b, b * ((b * 0.6 + 0.4) * 0.6 + 0.4), b * (b * b * 0.6 + 0.4));
    var c = (vec3<f32>(s_rg, s_rg, s) + warm) * 0.96 + 0.03;
    // 1.8.9 night vision scales the sum by its largest channel before anything is cut to 1
    // (measured on the real client).
    if frame.extra.x > 0.5 {
        c = saturate(vec3<f32>(0.22, 0.28, 0.25) + saturate(c) * 0.75);
    }
    if frame.extra.y > 0.0 {
        let peak = max(c.r, max(c.g, c.b));
        c = mix(c, c / peak, frame.extra.y);
    }
    c = saturate(c);
    let inv = 1.0 - c;
    let square = inv * inv;
    c = mix(c, 1.0 - square * square, frame.light.y);
    return saturate(c * 0.96 + 0.03);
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

// The beams of 1.21.11 only take the air's fog, by how far ahead they are and not by distance: they
// stay visible beyond the edge of the loaded world (oracle run 52337471120).
fn beam_fog(v: BeamOut) -> f32 {
    if fog.edge.z < 0.5 {
        return fog_factor(length(v.rel));
    }
    let air = (v.depth - fog.eye_start.w) / (fog.color_end.w - fog.eye_start.w);
    return clamp(air, 0.0, 1.0);
}

fn apply_fog(rgb: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    return mix(rgb, fog.color_end.rgb, fog_at(rel));
}

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = frame.view_proj * vec4<f32>(v.pos - frame.origin.xyz, 1.0);
    out.uv = v.uv;
    out.color = vec4<f32>(v.color.rgb * lightmap(v.light.x, v.light.y), v.color.a);
    out.light = v.light;
    out.rel = v.pos - frame.origin.xyz - fog.eye_start.xyz;
    return out;
}

@vertex
fn vs_beam(v: VertexIn) -> BeamOut {
    var out: BeamOut;
    out.clip = frame.view_proj * vec4<f32>(v.pos - frame.origin.xyz, 1.0);
    out.uv = v.uv;
    out.color = v.color;
    out.light = v.light;
    out.rel = v.pos - frame.origin.xyz - fog.eye_start.xyz;
    out.depth = out.clip.w;
    return out;
}

@fragment
fn fs_main(v: LitIn) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(sheet, sheet_sampler, v.uv, 0.0);
    if texel.a * v.color.a < 0.1 {
        discard;
    }
    return vec4<f32>(apply_fog(texel.rgb * v.color.rgb, v.rel), 1.0);
}

@fragment
fn fs_beam(v: BeamOut) -> @location(0) vec4<f32> {
    let along = fract(v.uv.y * 0.5 - frame.light.w * 0.25);
    let uv = vec2<f32>(v.uv.x, v.light.x + along * v.light.y);
    let texel = textureSampleLevel(sheet, sheet_sampler, uv, 0.0);
    let alpha = texel.a * v.color.a;
    return vec4<f32>(mix(texel.rgb * v.color.rgb, fog.color_end.rgb, beam_fog(v)), alpha);
}
