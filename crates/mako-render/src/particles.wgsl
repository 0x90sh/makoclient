struct Frame {
    view_proj: mat4x4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    light: vec4<f32>,
    fog_color_end: vec4<f32>,
    fog_eye_start: vec4<f32>,
    fog_hit: vec4<f32>,
    fog_edge: vec4<f32>,
    extra: vec4<f32>,
    origin: vec4<f32>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var sheet: texture_2d<f32>;
@group(0) @binding(2) var sheet_sampler: sampler;

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) rel: vec3<f32>,
};

// `level` is the light level's share of the full 15.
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
    // A boss bar takes its share before the light is cut at full (`BOSS_LIGHT` in daylight.rs).
    c = (c * 0.96 + 0.03) * mix(vec3<f32>(1.0), vec3<f32>(0.7, 0.6, 0.6), frame.origin.w);
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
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
        return modern_lightmap(sky, block, frame.light.w);
    }
    let sun = frame.light.x;
    let s = level_brightness(sky) * (sun * 0.95 + 0.05);
    let b = level_brightness(block) * (frame.light.w * 0.1 + 1.5);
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

/// A corner of a square that lies along its way (`ParticleInstance::along`): up is the way, right
/// is level until the square is turned about the way.
fn along_way(light: vec4<f32>, corner: vec2<f32>) -> vec3<f32> {
    let yaw = light.x * 255.0 / 256.0 * 6.2831853;
    let pitch = (light.y * 255.0 / 254.0 - 0.5) * 3.1415927;
    let turn = (light.w * 255.0 - 1.0 + (light.z * 255.0 - 129.0) / 125.0) / 126.0 * 6.2831853;
    let way = vec3<f32>(sin(yaw) * cos(pitch), sin(pitch), cos(yaw) * cos(pitch));
    let level = vec3<f32>(cos(yaw), 0.0, -sin(yaw));
    let right = level * cos(turn) + cross(way, level) * sin(turn);
    return right * corner.x + way * corner.y;
}

@vertex
fn vs_main(
    @builtin(vertex_index) corner: u32,
    @location(0) position: vec3<f32>,
    @location(1) half_size: f32,
    @location(2) uv_rect: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) light: vec4<f32>,
) -> VertexOut {
    let cx = select(-1.0, 1.0, (corner & 1u) == 1u);
    let cy = select(-1.0, 1.0, (corner & 2u) == 2u);
    let flat = light.w > 0.5;
    let across = select(frame.right.xyz, vec3<f32>(1.0, 0.0, 0.0), flat);
    let along = select(frame.up.xyz, vec3<f32>(0.0, 0.0, 1.0), flat);
    var x = cx;
    var y = cy;
    // A turned square: 1/255..127/255 in the flag's byte is one whole turn.
    if light.w > 0.0 && !flat {
        let turn = (light.w * 255.0 - 1.0) / 126.0 * 6.2831853;
        let c = cos(turn);
        let s = sin(turn);
        x = cx * c - cy * s;
        y = cx * s + cy * c;
    }
    var offset = across * x + along * y;
    let mark = light.z * 255.0;
    if mark > 128.5 && mark < 254.5 {
        offset = along_way(light, vec2<f32>(cx, cy));
    }
    let local = position - frame.origin.xyz + offset * half_size;
    var out: VertexOut;
    out.clip = frame.view_proj * vec4<f32>(local, 1.0);
    out.uv = vec2<f32>(
        select(uv_rect.x, uv_rect.z, cx > 0.0),
        select(uv_rect.w, uv_rect.y, cy > 0.0),
    );
    var lit = vec3<f32>(1.0);
    if light.z <= 0.5 {
        lit = lightmap(light.x, light.y);
    }
    out.color = vec4<f32>(color.rgb * lit, color.a);
    out.rel = local - frame.fog_eye_start.xyz;
    return out;
}

fn fog_factor(distance: f32) -> f32 {
    if frame.fog_eye_start.w < 0.0 {
        return 1.0 - exp(-frame.fog_color_end.w * distance);
    }
    return clamp(
        (distance - frame.fog_eye_start.w) / (frame.fog_color_end.w - frame.fog_eye_start.w),
        0.0,
        1.0,
    );
}

// 1.21.11 has two fogs, the air's (or water's) by distance and the one that hides the edge of the
// loaded world, and draws the thicker. `fog_edge` holds the second one; 1.8.9 leaves it at zero.
fn fog_at(rel: vec3<f32>) -> f32 {
    if frame.fog_edge.z < 0.5 {
        return fog_factor(length(rel));
    }
    let air = (length(rel) - frame.fog_eye_start.w) / (frame.fog_color_end.w - frame.fog_eye_start.w);
    let across = max(length(rel.xz), abs(rel.y));
    let far = (across - frame.fog_edge.x) / (frame.fog_edge.y - frame.fog_edge.x);
    return clamp(max(air, far), 0.0, 1.0);
}

fn fogged(c: vec4<f32>, rel: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(mix(c.rgb, frame.fog_color_end.rgb, fog_at(rel)), c.a);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(sheet, sheet_sampler, in.uv);
    let c = texel * in.color;
    if c.a <= 0.004 {
        discard;
    }
    return fogged(c, in.rel);
}

/// The depth of the nearest see-through block of every pixel (`v774/behind_glass.rs`).
@group(1) @binding(0) var see_through: texture_depth_2d;

fn before_glass(clip: vec4<f32>) -> bool {
    return clip.z <= textureLoad(see_through, vec2<i32>(clip.xy), 0);
}

@fragment
fn fs_behind(in: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSample(sheet, sheet_sampler, in.uv);
    let c = texel * in.color;
    if c.a <= 0.004 || before_glass(in.clip) {
        discard;
    }
    return fogged(c, in.rel);
}
