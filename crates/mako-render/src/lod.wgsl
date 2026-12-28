struct Frame {
    view_proj: mat4x4<f32>,
    light: vec4<f32>,
    camera_block: vec4<i32>,
    camera_frac: vec4<f32>,
};

struct Fog {
    color_end: vec4<f32>,
    eye_start: vec4<f32>,
    hit: vec4<f32>,
    edge: vec4<f32>,
};

struct Tile {
    origin: vec2<i32>,
    cell: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var<uniform> fog: Fog;
@group(0) @binding(2) var<storage, read> tiles: array<Tile>;
@group(0) @binding(3) var<storage, read> materials: array<vec4<f32>>;
@group(0) @binding(4) var atlas: texture_2d<f32>;
@group(0) @binding(5) var atlas_sampler: sampler;

const NO_MATERIAL: u32 = 4095u;
const HOLE_SHADE: f32 = 0.3;
const FLAG_WATER: u32 = 1u;
const FLAG_CUTOUT: u32 = 2u;
const CROSS_INSET: f32 = 0.0625;

// Bits as pack_quad in lod.rs writes them.
struct QuadInput {
    @location(0) words: vec4<u32>,
};

struct VertexOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) light: vec3<f32>,
    @location(2) rel: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) @interpolate(flat) material: u32,
    @location(5) @interpolate(flat) flags: u32,
};

fn level_brightness(level: f32) -> f32 {
    let b = clamp(level, 0.0, 15.0) / 15.0;
    let ambient = frame.light.z;
    return (b / (4.0 - 3.0 * b)) * (1.0 - ambient) + ambient;
}

fn sky_lightmap(sky: f32) -> vec3<f32> {
    let sun = frame.light.x;
    let s = level_brightness(sky) * (sun * 0.95 + 0.05);
    let b = level_brightness(0.0) * (frame.light.w * 0.1 + 1.5);
    let s_rg = s * (sun * 0.65 + 0.35);
    let warm = vec3<f32>(b, b * ((b * 0.6 + 0.4) * 0.6 + 0.4), b * (b * b * 0.6 + 0.4));
    var c = clamp((vec3<f32>(s_rg, s_rg, s) + warm) * 0.96 + 0.03, vec3<f32>(0.0), vec3<f32>(1.0));
    let inv = vec3<f32>(1.0) - c;
    let boosted = vec3<f32>(1.0) - inv * inv * inv * inv;
    c = mix(c, boosted, frame.light.y);
    return clamp(c * 0.96 + 0.03, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn height(packed: u32) -> f32 {
    return f32(packed) * (1.0 / 16.0) - 64.0;
}

fn face_shade(face: u32) -> f32 {
    switch face {
        case 0u: { return 1.0; }
        case 1u: { return 0.5; }
        case 2u, 3u: { return 0.8; }
        case 4u, 5u: { return 0.6; }
        default: { return 1.0; }
    }
}

// A wall seen from behind is always covered by the block it belongs to.
fn faces_away(face: u32, rel: vec3<f32>) -> bool {
    switch face {
        case 2u: { return rel.z < 0.0; }
        case 3u: { return rel.z > 0.0; }
        case 4u: { return rel.x < 0.0; }
        case 5u: { return rel.x > 0.0; }
        default: { return false; }
    }
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, quad: QuadInput) -> VertexOutput {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    let w = quad.words;
    let cell = vec2<f32>(f32(w.x & 31u), f32((w.x >> 5u) & 31u));
    let tile = tiles[(w.x >> 18u) & 8191u];
    let face = (w.x >> 15u) & 7u;
    let water = w.x >> 31u;
    let low = height(w.y & 8191u);
    let high = height((w.y >> 13u) & 8191u);
    let run = (cell.x + corner.x * f32((w.x >> 10u) & 31u)) * tile.cell;
    let line = cell.y * tile.cell;
    let wall = mix(low, high, corner.y);
    var local: vec3<f32>;
    var uv: vec2<f32>;
    switch face {
        case 0u, 1u: {
            local = vec3<f32>(run, high, line + corner.y * tile.cell);
            uv = local.xz;
        }
        case 2u, 3u: {
            local = vec3<f32>(run, wall, line);
            uv = vec2<f32>(local.x, -local.y);
        }
        case 6u, 7u: {
            let along = mix(CROSS_INSET, 1.0 - CROSS_INSET, corner.x);
            let across = select(along, 1.0 - along, face == 7u);
            local = vec3<f32>(
                (cell.x + across) * tile.cell,
                wall,
                (cell.y + along) * tile.cell,
            );
            uv = vec2<f32>(corner.x * 0.999, -wall);
        }
        default: {
            local = vec3<f32>(line, wall, run);
            uv = vec2<f32>(local.z, -local.y);
        }
    }
    let base = vec2<f32>(tile.origin - frame.camera_block.xz) - frame.camera_frac.xz;
    let rel = vec3<f32>(base.x + local.x, local.y - frame.camera_frac.y, base.y + local.z);
    let packed = (w.w >> (8u * (index & 3u))) & 255u;
    let sky = f32(packed >> 2u) * 0.25;
    let occlusion = 1.0 - 0.2 * f32(packed & 3u);
    var out: VertexOutput;
    out.clip = frame.view_proj * vec4<f32>(rel, 1.0);
    if frame.camera_block.y != 0 && water == 0u && faces_away(face, rel) {
        out.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    out.color = unpack4x8unorm(w.z).rgb;
    out.light = sky_lightmap(sky) * (occlusion * face_shade(face));
    out.rel = rel;
    out.uv = uv;
    out.material = ((w.y >> 28u) << 8u) | (w.z >> 24u);
    let cutout = select(0u, FLAG_CUTOUT, face >= 6u);
    out.flags = (water * FLAG_WATER) | cutout | (((w.y >> 26u) & 3u) << 2u);
    return out;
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

fn sample_tile(rect: vec4<f32>, f: vec2<f32>, gx: vec2<f32>, gy: vec2<f32>) -> vec4<f32> {
    let size = rect.zw - rect.xy;
    return textureSampleGrad(atlas, atlas_sampler, rect.xy + f * size, gx * size, gy * size);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let gx = dpdx(in.uv);
    let gy = dpdy(in.uv);
    var rgb = in.color;
    if in.material != NO_MATERIAL {
        let at = in.material * 3u;
        let flags = materials[at + 2u];
        let f = rotate_uv(fract(in.uv), (in.flags >> 2u) & 3u);
        let texel = sample_tile(materials[at], f, gx, gy);
        if (in.flags & FLAG_WATER) != 0u {
            rgb = mix(in.color, texel.rgb, texel.a);
        } else {
            if (in.flags & FLAG_CUTOUT) != 0u && texel.a < 0.1 {
                discard;
            }
            var c = texel.rgb * select(vec3<f32>(1.0), in.color, flags.x > 0.5);
            if flags.y > 0.5 {
                let over = sample_tile(materials[at + 1u], f, gx, gy);
                c = mix(c, over.rgb * in.color, over.a);
            }
            rgb = select(mix(in.color * HOLE_SHADE, c, texel.a), c, (in.flags & FLAG_CUTOUT) != 0u);
        }
    }
    let lit = rgb * in.light;
    let fogged = mix(lit, fog.color_end.rgb, fog_at(in.rel));
    return vec4<f32>(fogged, 1.0);
}
