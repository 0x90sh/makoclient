struct Weather {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    params: vec4<f32>,
    origin: vec4<f32>,
    fog_color_end: vec4<f32>,
    fog_eye_start: vec4<f32>,
    fog_hit: vec4<f32>,
    fog_edge: vec4<f32>,
};

@group(0) @binding(0) var<uniform> weather: Weather;
@group(0) @binding(1) var rain_texture: texture_2d<f32>;
@group(0) @binding(2) var snow_texture: texture_2d<f32>;
@group(0) @binding(3) var streak_sampler: sampler;

struct StreakIn {
    @builtin(vertex_index) index: u32,
    @location(0) column: vec3<f32>,
    @location(1) flags: u32,
};

struct StreakOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) flags: u32,
    @location(2) alpha: f32,
    @location(3) @interpolate(flat) light: vec3<f32>,
    @location(4) reach: vec2<f32>,
};

// The 1.21.11 fog, as `fog_at` in shader.wgsl; 1.8.9's rain has none.
fn fog_share(reach: vec2<f32>) -> f32 {
    if weather.fog_edge.z < 0.5 {
        return 0.0;
    }
    let start = weather.fog_eye_start.w;
    let air = (reach.x - start) / (weather.fog_color_end.w - start);
    let far = (reach.y - weather.fog_edge.x) / (weather.fog_edge.y - weather.fog_edge.x);
    return clamp(max(air, far), 0.0, 1.0);
}

fn fogged(rgb: vec3<f32>, reach: vec2<f32>) -> vec3<f32> {
    return mix(rgb, weather.fog_color_end.rgb, fog_share(reach));
}

fn fog_reach(rel: vec3<f32>) -> vec2<f32> {
    return vec2<f32>(length(rel), max(length(rel.xz), abs(rel.y)));
}

fn corner(index: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    return corners[index];
}

fn column_random(x: f32, z: f32) -> f32 {
    var h = bitcast<u32>(i32(x)) * 1664525u ^ bitcast<u32>(i32(z)) * 1013904223u;
    h = (h ^ (h >> 13u)) * 1540483477u;
    h = h ^ (h >> 15u);
    return f32(h & 65535u) / 65536.0;
}

fn pick(x: f32, z: f32, salt: f32) -> f32 {
    return column_random(x + salt * 31.0, z - salt * 57.0);
}

/// A number of the normal distribution.
fn normal(x: f32, z: f32, salt: f32) -> f32 {
    let r = sqrt(-2.0 * log(max(pick(x, z, salt), 0.00002)));
    return r * cos(6.2831853 * pick(x, z, salt + 1.0));
}

/// The texture coordinates of a 1.21.11 streak. The rain falls 3/32 to 4/32 of its texture in a
/// tick, the snow 1/512; every snow column also has its own steady drift, spread normally by 0.01
/// of the texture across and 0.001 along in a tick (`1.21.11-weather-probe`).
fn modern_uv(across: f32, height: f32, x: f32, z: f32, snow: bool) -> vec2<f32> {
    let ticks = weather.eye.w * 20.0;
    let start = pick(x, z, 0.0);
    if snow {
        return vec2<f32>(
            across + pick(x, z, 1.0) + ticks * 0.01 * normal(x, z, 2.0),
            start - height * 0.25 - ticks * (1.0 / 512.0 + 0.001 * normal(x, z, 4.0)),
        );
    }
    return vec2<f32>(across, start - height * 0.25 - ticks * (3.0 + pick(x, z, 1.0)) / 32.0);
}

@vertex
fn vs_streak(v: StreakIn) -> StreakOut {
    let c = corner(v.index);
    let snow = (v.flags & 1u) == 1u;
    let radius = weather.params.y;
    // Columns are integer blocks and the origin an integer block, so this
    // difference is exact; the eye is relative to the origin too. Everything
    // below works near zero and stays precise far from 0,0.
    let column = v.column - weather.origin.xyz;
    let center = vec2<f32>(column.x + 0.5, column.z + 0.5);
    let offset = center - weather.eye.xz;
    let dist2 = dot(offset, offset);
    let dir = offset / max(sqrt(dist2), 0.001);
    let right = vec2<f32>(-dir.y, dir.x) * 0.5;
    let xz = center + right * (c.x * 2.0 - 1.0);
    let low = max(weather.eye.y - radius, column.y);
    let high = max(weather.eye.y + radius, column.y);
    let y_rel = mix(low, high, c.y);
    // The texture scrolls with the world height, not the relative one.
    let y = y_rel + weather.origin.y;
    let r = column_random(v.column.x, v.column.z);
    let t = weather.eye.w;
    var uv: vec2<f32>;
    var falloff: f32;
    if snow {
        uv = vec2<f32>(c.x + sin(t * 0.6 + r * 6.2831) * 0.12, y * 0.25 + t * (0.35 + r * 0.1) + r);
        falloff = (1.0 - dist2 / (radius * radius)) * 0.3 + 0.5;
    } else {
        uv = vec2<f32>(c.x, y * 0.25 + t * (1.875 + r * 0.625) + r * 3.0);
        falloff = (1.0 - dist2 / (radius * radius)) * 0.5 + 0.5;
    }
    var out: StreakOut;
    if weather.origin.w > 0.5 {
        uv = modern_uv(c.x, y, v.column.x, v.column.z, snow);
        falloff = max(1.0 - dist2 / (radius * radius), 0.0) * select(0.5, 0.3, snow) + 0.5;
        out.light = vec3<f32>(
            f32((v.flags >> 1u) & 1023u),
            f32((v.flags >> 11u) & 1023u),
            f32(v.flags >> 21u),
        ) / 1023.0;
    }
    out.clip = weather.view_proj * vec4<f32>(xz.x, y_rel, xz.y, 1.0);
    out.uv = uv;
    out.flags = v.flags;
    out.alpha = clamp(falloff, 0.0, 1.0) * weather.params.x;
    out.reach = fog_reach(vec3<f32>(xz.x, y_rel, xz.y) - weather.eye.xyz);
    return out;
}

fn texel_at(uv: vec2<f32>, size: vec2<u32>) -> vec2<u32> {
    return min(vec2<u32>(fract(uv) * vec2<f32>(size)), size - 1u);
}

fn streak(v: StreakOut) -> vec4<f32> {
    if weather.origin.w > 0.5 {
        // 1.21.11 takes the nearest texel.
        var near: vec4<f32>;
        if (v.flags & 1u) == 1u {
            near = textureLoad(snow_texture, texel_at(v.uv, textureDimensions(snow_texture)), 0);
        } else {
            near = textureLoad(rain_texture, texel_at(v.uv, textureDimensions(rain_texture)), 0);
        }
        return vec4<f32>(fogged(near.rgb * v.light, v.reach), near.a * v.alpha);
    }
    // One fetch per pixel. The textures have a single mip level, so the explicit level changes
    // nothing and allows the branch.
    var texel: vec4<f32>;
    if (v.flags & 1u) == 1u {
        texel = textureSampleLevel(snow_texture, streak_sampler, v.uv, 0.0);
    } else {
        texel = textureSampleLevel(rain_texture, streak_sampler, v.uv, 0.0);
    }
    let sky = f32((v.flags >> 8u) & 255u) / 15.0;
    let block = f32((v.flags >> 16u) & 255u) / 15.0;
    let light = max(sky * weather.params.z, block);
    let shade = 0.15 + 0.85 * clamp(light, 0.0, 1.0);
    return vec4<f32>(fogged(texel.rgb * shade, v.reach), texel.a * v.alpha);
}

@fragment
fn fs_streak(v: StreakOut) -> @location(0) vec4<f32> {
    return streak(v);
}

/// The depth of the nearest see-through block of every pixel (`v774/behind_glass.rs`).
@group(1) @binding(0) var see_through: texture_depth_2d;

fn before_glass(clip: vec4<f32>) -> bool {
    return clip.z <= textureLoad(see_through, vec2<i32>(clip.xy), 0);
}

@fragment
fn fs_streak_behind(v: StreakOut) -> @location(0) vec4<f32> {
    if before_glass(v.clip) {
        discard;
    }
    return streak(v);
}

struct BoltIn {
    @location(0) pos: vec3<f32>,
    @location(1) alpha: f32,
};

struct BoltOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) alpha: f32,
    @location(1) reach: vec2<f32>,
};

@vertex
fn vs_bolt(v: BoltIn) -> BoltOut {
    var out: BoltOut;
    out.clip = weather.view_proj * vec4<f32>(v.pos - weather.origin.xyz, 1.0);
    out.alpha = v.alpha * weather.params.w;
    out.reach = fog_reach(v.pos - weather.origin.xyz - weather.eye.xyz);
    return out;
}

@fragment
fn fs_bolt(v: BoltOut) -> @location(0) vec4<f32> {
    return vec4<f32>(fogged(vec3<f32>(0.45, 0.45, 0.5), v.reach), v.alpha);
}

/// The 1.21.11 fog takes its share of the colour and of the strength: a layer adds 33 of 255 at 13
/// blocks and 31 at 44.
@fragment
fn fs_modern_bolt(v: BoltOut) -> @location(0) vec4<f32> {
    let fade = 1.0 - fog_share(v.reach);
    return vec4<f32>(vec3<f32>(0.45, 0.45, 0.5) * fade, v.alpha * fade);
}
