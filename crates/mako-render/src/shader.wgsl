struct Frame {
    view_proj: mat4x4<f32>,
    light: vec4<f32>,
    extra: vec4<f32>,
    origin: vec4<i32>,
    eye: vec4<f32>,
    /// The clock of the section fades and how long one takes, both in its steps.
    fade: vec4<f32>,
};

struct Statics {
    tiles: array<vec4<f32>, 4096>,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<storage, read> statics: Statics;
@group(0) @binding(2) var atlas: texture_2d<f32>;
@group(0) @binding(3) var atlas_sampler: sampler;
@group(0) @binding(4) var<storage, read> origins: array<vec4<i32>>;

struct Fog {
    color_end: vec4<f32>,
    eye_start: vec4<f32>,
    hit: vec4<f32>,
    edge: vec4<f32>,
};

@group(0) @binding(5) var<uniform> fog: Fog;
@group(0) @binding(6) var<storage, read> palettes: array<u32>;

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
// It measures both at the corners of a face, like the real client: `rel` then carries how thick they
// are there, and the way from the eye on 1.8.9.
fn fog_at(rel: vec3<f32>) -> f32 {
    if fog.edge.z < 0.5 {
        return fog_factor(length(rel));
    }
    return clamp(max(rel.x, rel.y), 0.0, 1.0);
}

/// A section that has just come into view turns from the fog's colour into its own.
fn faded(rgb: vec3<f32>, shown: f32) -> vec3<f32> {
    return mix(fog.color_end.rgb, rgb, shown);
}

fn corner_fog(rel: vec3<f32>) -> vec3<f32> {
    if fog.edge.z < 0.5 {
        return rel;
    }
    let across = max(length(rel.xz), abs(rel.y));
    return vec3<f32>(
        (length(rel) - fog.eye_start.w) / (fog.color_end.w - fog.eye_start.w),
        (across - fog.edge.x) / (fog.edge.y - fog.edge.x),
        0.0,
    );
}

fn apply_fog(rgb: vec3<f32>, rel: vec3<f32>) -> vec3<f32> {
    return mix(rgb, fog.color_end.rgb, fog_at(rel));
}

fn palette_tint(base: u32, index: u32) -> vec3<f32> {
    let packed = palettes[base + index];
    return vec3<f32>(
        f32((packed >> 16u) & 0xFFu),
        f32((packed >> 8u) & 0xFFu),
        f32(packed & 0xFFu),
    ) * (1.0 / 255.0);
}

struct VertexInput {
    @location(0) packed: vec3<u32>,
    @location(1) section: u32,
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) shade: vec3<f32>,
    @location(3) @interpolate(flat) tint: vec3<f32>,
    @location(4) @interpolate(flat) overlay: f32,
    @location(5) rel: vec3<f32>,
    @location(6) @interpolate(flat) one_sided: f32,
    @location(7) @interpolate(flat) shown: f32,
};

fn corner_uv(face: u32, corner: u32) -> vec2<f32> {
    let hi = f32((corner >> 1u) & 1u);
    let lo = f32(((corner + 1u) >> 1u) & 1u);
    if face == 0u {
        return vec2<f32>(lo, 1.0 - hi);
    }
    if face == 1u {
        return vec2<f32>(lo, hi);
    }
    return vec2<f32>(hi, lo);
}

fn rotate_uv(uv: vec2<f32>, rotation: u32) -> vec2<f32> {
    if rotation == 1u {
        return vec2<f32>(uv.y, 1.0 - uv.x);
    }
    if rotation == 2u {
        return vec2<f32>(1.0 - uv.x, 1.0 - uv.y);
    }
    if rotation == 3u {
        return vec2<f32>(1.0 - uv.y, uv.x);
    }
    return uv;
}

/// The shade of a block entity's face under the two lamps of the entity pass. The Nether's second
/// lamp shines from below: faces that look up or down get 0.885 there, the sides stay (tops are
/// 0.87 to 0.89 of the overworld's on real frames, run 52142095607).
fn entity_lamps(shade: f32) -> f32 {
    let level = shade > 0.97 || shade < 0.43;
    return select(shade, 0.885, frame.extra.x < -0.5 && level);
}

fn face_shade(face: u32) -> f32 {
    // Block entities bring the shade of their own lamps, see `entity_lamps`.
    if face == 7u {
        return 1.0;
    }
    // The 1.21.11 Nether lights the top and the bottom of blocks alike.
    if frame.extra.x < -0.5 && face != 2u && face != 3u && face != 4u && face != 5u {
        return 0.9;
    }
    switch face {
        case 1u: {
            return 0.5;
        }
        case 2u, 3u: {
            return 0.8;
        }
        case 4u, 5u: {
            return 0.6;
        }
        default: {
            return 1.0;
        }
    }
}

fn level_brightness(level: f32) -> f32 {
    let b = clamp(level, 0.0, 15.0) / 15.0;
    let ambient = frame.light.z;
    return (b / (4.0 - 3.0 * b)) * (1.0 - ambient) + ambient;
}

fn light_curve(level: f32) -> f32 {
    let b = clamp(level / 15.0, 0.0, 1.0);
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
        c = clamp(vec3<f32>(0.22, 0.28, 0.25) + clamp(c, vec3<f32>(0.0), vec3<f32>(1.0)) * 0.75, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if frame.extra.y > 0.0 {
        let peak = max(c.r, max(c.g, c.b));
        c = mix(c, c / peak, frame.extra.y);
    }
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let inv = vec3<f32>(1.0) - c;
    let boosted = vec3<f32>(1.0) - inv * inv * inv * inv;
    c = mix(c, boosted, frame.light.y);
    return clamp(c * 0.96 + 0.03, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn terrain_vertex(in: VertexInput) -> VertexOutput {
    let w0 = in.packed.x;
    let w1 = in.packed.y;
    let w2 = in.packed.z;
    let face = (w0 >> 29u) & 7u;
    let sky = f32(w2 & 0xFFu) * (1.0 / 16.0);
    let block = f32((w2 >> 8u) & 0xFFu) * (1.0 / 16.0);
    // Terrain faces count 0.2 per occluding corner cell, model vertices carry tenths (bilinear mix).
    var steps = (w2 >> 16u) & 7u;
    // 1.21.11 model vertices: four occluders are 0.8, which the three bits carry as 7.
    if face == 7u && steps == 7u && frame.extra.w > 0.0 {
        steps = 8u;
    }
    let occlusion = 1.0 - select(0.2, 0.1, face == 7u) * f32(steps);
    let tint_top = (w2 >> 31u) << 6u;

    var local: vec3<f32>;
    var tile: u32;
    var overlay_tile: u32 = 0u;
    var tint_index: u32;
    var cuv: vec2<f32>;
    var shade_face: u32 = face;
    var entity_shade = 1.0;
    if face == 7u {
        let whole = vec3<f32>(
            f32(w0 & 0x1FFu),
            f32((w0 >> 9u) & 0x1FFu),
            f32((w0 >> 18u) & 0x1FFu),
        );
        let fraction = vec3<f32>(
            f32((w2 >> 19u) & 7u),
            f32((w2 >> 22u) & 7u),
            f32((w2 >> 25u) & 7u),
        ) * 0.125;
        local = (whole + fraction - vec3<f32>(16.0)) * (1.0 / 16.0);
        tile = w1 & 0xFFFu;
        tint_index = ((w1 >> 26u) & 0xFu) | (((w1 >> 30u) & 3u) << 4u) | tint_top;
        cuv = vec2<f32>(f32((w1 >> 12u) & 0x7Fu), f32((w1 >> 19u) & 0x7Fu)) * (1.0 / 64.0);
        shade_face = (w2 >> 28u) & 7u;
        if shade_face == 7u {
            entity_shade = entity_lamps(f32(tint_index) / 63.0);
            tint_index = 0u;
        }
    } else {
        // Cross quads carry one extra block on x and z, which leaves room for their random offset.
        let bias = select(vec3<f32>(0.0), vec3<f32>(16.0, 0.0, 16.0), face == 6u);
        local = (vec3<f32>(
            f32(w0 & 0x1FFu),
            f32((w0 >> 9u) & 0x1FFu),
            f32((w0 >> 18u) & 0x1FFu),
        ) - bias) * (1.0 / 16.0);
        let corner = (w0 >> 27u) & 3u;
        tile = w1 & 0xFFFu;
        overlay_tile = (w1 >> 12u) & 0xFFFu;
        tint_index = ((w1 >> 24u) & 0xFu) | (((w1 >> 30u) & 3u) << 4u) | tint_top;
        let rotation = (w1 >> 28u) & 3u;
        cuv = rotate_uv(corner_uv(face, corner), rotation);
    }
    let r0 = statics.tiles[tile];
    let r1 = statics.tiles[overlay_tile];

    var out: VertexOutput;
    let section = origins[in.section];
    let world = vec3<f32>(section.xyz - frame.origin.xyz) + local;
    out.clip = frame.view_proj * vec4<f32>(world, 1.0);
    out.rel = corner_fog(world - frame.eye.xyz);
    out.uv0 = mix(r0.xy, r0.zw, cuv);
    out.uv1 = mix(r1.xy, r1.zw, cuv);
    // Boss bar darkening: the terrain's light is multiplied by (0.85, 0.73, 0.73) at full strength,
    // fitted on the real client's wither frames. The amount rides in the origin's fourth lane.
    let boss = bitcast<f32>(frame.origin.w);
    out.shade = lightmap(sky, block) * (occlusion * face_shade(shade_face) * entity_shade)
        * mix(vec3<f32>(1.0), vec3<f32>(0.85, 0.73, 0.73), boss);
    // The palette's place, and over it when a new section came into view (0: long ago).
    let lane = bitcast<u32>(section.w);
    let stamp = lane >> 24u;
    out.tint = palette_tint(lane & 0xFFFFFFu, tint_index);
    out.shown = 1.0;
    if stamp > 0u {
        let age = (frame.fade.x - f32(stamp - 1u) + 255.0) % 255.0;
        out.shown = clamp(age / frame.fade.y, 0.0, 1.0);
    }
    out.overlay = select(0.0, 1.0, overlay_tile != 0u);
    // Model quads are one-sided like the vanilla block models: the back is culled.
    out.one_sided = select(0.0, 1.0, face == 7u);
    return out;
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    return terrain_vertex(in);
}

fn surface(uv0: vec2<f32>, uv1: vec2<f32>, tint: vec3<f32>, overlay: f32, shade: vec3<f32>) -> vec4<f32> {
    let base = textureSample(atlas, atlas_sampler, uv0);
    // Only grass block sides carry an overlay; skip the second atlas read for every other face.
    // Derivatives are taken here, in uniform control flow, so the branch can sample with them.
    let dx = dpdx(uv1);
    let dy = dpdy(uv1);
    if overlay == 0.0 {
        return vec4<f32>(base.rgb * tint * shade, base.a);
    }
    let over = textureSampleGrad(atlas, atlas_sampler, uv1, dx, dy);
    let rgb = mix(base.rgb, over.rgb * tint, over.a);
    return vec4<f32>(rgb * shade, base.a);
}

@fragment
fn fs_opaque(in: VertexOutput) -> @location(0) vec4<f32> {
    let c = surface(in.uv0, in.uv1, in.tint, in.overlay, in.shade);
    return vec4<f32>(apply_fog(faded(c.rgb, in.shown), in.rel), 1.0);
}

@fragment
fn fs_cutout(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if !front && in.one_sided > 0.5 {
        discard;
    }
    let c = surface(in.uv0, in.uv1, in.tint, in.overlay, in.shade);
    if c.a < 0.1 {
        discard;
    }
    return vec4<f32>(apply_fog(faded(c.rgb, in.shown), in.rel), 1.0);
}

@fragment
fn fs_translucent(in: VertexOutput) -> @location(0) vec4<f32> {
    let c = surface(in.uv0, in.uv1, in.tint, in.overlay, in.shade);
    return vec4<f32>(apply_fog(faded(c.rgb, in.shown), in.rel), c.a);
}
