// Entity boxes sent as one record each, `BoxInstance` in entity_boxes.rs. Follows entities.wgsl.

struct BoxIn {
    @location(0) x_axis: vec3<f32>,
    @location(1) y_axis: vec3<f32>,
    @location(2) z_axis: vec3<f32>,
    @location(3) at: vec3<f32>,
    // The near corner in pixels, then how far the box grows on every side.
    @location(4) origin_grow: vec4<f32>,
    // The size in pixels, then the hurt or flash tint.
    @location(5) size_hurt: vec4<f32>,
    @location(6) color: vec4<f32>,
    // The light of the place; for a glow the scroll of its texture in texels.
    @location(7) lamp: vec3<f32>,
    // Where the texture starts on the sheet, then where the box starts in the texture, moved by
    // PLACE_BIAS. The four highest bits of the third are the flags.
    @location(8) place: vec4<u32>,
};

// `VertexOut`, with positions that are the same in every pipeline: a glint or a glow lies exactly
// on the box drawn before it.
struct RecordOut {
    @invariant @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) extra: vec2<f32>,
    @location(3) rel: vec3<f32>,
};

const PIXEL: f32 = 0.0625;
const PLACE_BIAS: f32 = 2048.0;
const ARMOUR_SHEET: vec2<f32> = vec2<f32>(64.0, 32.0);

// Flags.
const GLINT: u32 = 1u;
const GLOW: u32 = 2u;
const MIRRORED: u32 = 4u;
const TEXTURED: u32 = 8u;

// The two lamps shine from (x, y, -z) and (-x, y, z).
const LAMP_X: f32 = 0.16169042;
const LAMP_Y: f32 = 0.8084521;
const LAMP_Z: f32 = 0.56591646;
const LIGHT_AMBIENT: f32 = 0.4;
const LIGHT_DIFFUSE: f32 = 0.6;

// The corners of the six faces, `FACE_POINTS`: bits 0, 1 and 2 pick the far side in x, y and z.
const FACE_POINTS: array<u32, 24> = array<u32, 24>(
    0u, 1u, 3u, 2u,
    5u, 4u, 6u, 7u,
    4u, 0u, 2u, 6u,
    1u, 5u, 7u, 3u,
    4u, 5u, 1u, 0u,
    2u, 3u, 7u, 6u,
);
// Where each face starts and ends across the texture, in depths and widths of the box.
const FACE_ACROSS: array<vec4<f32>, 6> = array<vec4<f32>, 6>(
    vec4<f32>(1.0, 0.0, 1.0, 1.0),
    vec4<f32>(2.0, 1.0, 2.0, 2.0),
    vec4<f32>(0.0, 0.0, 1.0, 0.0),
    vec4<f32>(1.0, 1.0, 2.0, 1.0),
    vec4<f32>(1.0, 0.0, 1.0, 1.0),
    vec4<f32>(1.0, 1.0, 1.0, 2.0),
);

fn record(pos: vec3<f32>, uv: vec2<f32>, color: vec4<f32>, extra: vec2<f32>) -> RecordOut {
    let v = placed(pos, uv, color, extra);
    var out: RecordOut;
    out.clip = v.clip;
    out.uv = v.uv;
    out.color = v.color;
    out.extra = v.extra;
    out.rel = v.rel;
    return out;
}

// The light on a face looking along `normal`, which may have any length.
fn face_light(normal: vec3<f32>) -> f32 {
    let n = normal * inverseSqrt(max(dot(normal, normal), 1e-20));
    let up = LAMP_Y * n.y;
    let side = LAMP_X * n.x - LAMP_Z * n.z;
    return LIGHT_AMBIENT + LIGHT_DIFFUSE * (max(up + side, 0.0) + max(up - side, 0.0));
}

@vertex
fn vs_box(@builtin(vertex_index) index: u32, b: BoxIn) -> RecordOut {
    let face = index / 4u;
    let corner = index % 4u;
    let flags = b.place.z >> 12u;
    let mirrored = (flags & MIRRORED) != 0u;

    var face_points = FACE_POINTS;
    let bits = face_points[index];
    let far = vec3<bool>((bits & 1u) != 0u, (bits & 2u) != 0u, (bits & 4u) != 0u);
    let grow = b.origin_grow.w;
    let near_corner = b.origin_grow.xyz - grow;
    let far_corner = b.origin_grow.xyz + b.size_hurt.xyz + grow;
    let local = select(near_corner, far_corner, far) * PIXEL;
    let pos = b.x_axis * local.x + b.y_axis * local.y + b.z_axis * local.z + b.at;

    // A mirrored box swaps the pictures of its two side faces and turns every face round.
    let swapped = mirrored && (face == 2u || face == 3u);
    var face_across = FACE_ACROSS;
    let across = face_across[select(face, 5u - face, swapped)];
    let right = (corner == 1u || corner == 2u) != mirrored;
    let bottom = corner >= 2u;
    let sides = select(across.xy, across.zw, right);
    let depth = b.size_hurt.z;
    let u = sides.x * depth + sides.y * b.size_hurt.x;
    var v = select(0.0, depth, bottom);
    if face < 4u {
        v = depth + select(0.0, b.size_hurt.y, bottom);
    }
    let start = vec2<f32>(f32(b.place.z & 4095u), f32(b.place.w)) - PLACE_BIAS;
    let texel = start + vec2<f32>(u, v);
    let origin = vec2<f32>(f32(b.place.x), f32(b.place.y));
    let on_sheet = (origin + texel) / SHEET_SIZE;

    if (flags & GLINT) != 0u {
        return record(pos, texel / ARMOUR_SHEET, b.color, on_sheet);
    }
    if (flags & GLOW) != 0u {
        return record(pos, texel + b.lamp.xy, b.color, origin);
    }
    var axis = b.z_axis;
    if face >= 4u {
        axis = b.y_axis;
    } else if face >= 2u {
        axis = b.x_axis;
    }
    let light = face_light(select(-axis, axis, (face & 1u) == 1u));
    let lit = min(b.color.rgb * light, vec3<f32>(1.0)) * b.lamp;
    let textured = select(0.0, 1.0, (flags & TEXTURED) != 0u);
    return record(pos, on_sheet, vec4<f32>(lit, b.color.a), vec2<f32>(textured, b.size_hurt.w));
}

// A corner of an item model, `ModelVertex` in held_models.rs.
struct ModelVertex {
    @location(0) pos: vec3<f32>,
    // A place in the item atlas.
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
    @location(3) tint: u32,
};

// One place a model is drawn in, `ModelInstance`.
struct ModelIn {
    @location(4) x_axis: vec3<f32>,
    @location(5) y_axis: vec3<f32>,
    @location(6) z_axis: vec3<f32>,
    @location(7) at: vec3<f32>,
    // The light of the place, or the colour of a glint, then the hurt or flash tint.
    @location(8) lamp_hurt: vec4<f32>,
    // What leads from the atlas to the sheet, then to the place the glint follows.
    @location(9) to_sheet_shift: vec4<f32>,
    @location(10) tints: vec4<u32>,
    // The fifth tint, then whether this is the glint.
    @location(11) tint_glint: vec2<u32>,
};

const GLINT_TILE: f32 = 64.0;

@vertex
fn vs_model(v: ModelVertex, m: ModelIn) -> RecordOut {
    let pos = m.x_axis * v.pos.x + m.y_axis * v.pos.y + m.z_axis * v.pos.z + m.at;
    let on_sheet = (v.uv + m.to_sheet_shift.xy) / SHEET_SIZE;
    if m.tint_glint.y != 0u {
        let texel = v.uv + m.to_sheet_shift.zw;
        return record(pos, texel / GLINT_TILE, vec4<f32>(m.lamp_hurt.rgb, 1.0), on_sheet);
    }
    var tint = vec4<f32>(1.0);
    if v.tint < 5u {
        var tints = array<u32, 5>(m.tints.x, m.tints.y, m.tints.z, m.tints.w, m.tint_glint.x);
        tint = unpack4x8unorm(tints[v.tint]);
    }
    let normal = m.x_axis * v.normal.x + m.y_axis * v.normal.y + m.z_axis * v.normal.z;
    let lit = min(tint.rgb * face_light(normal), vec3<f32>(1.0)) * m.lamp_hurt.rgb;
    return record(pos, on_sheet, vec4<f32>(lit, tint.a), vec2<f32>(1.0, m.lamp_hurt.w));
}

// A letter or the background of a label, `LabelQuad` in label_quads.rs.
struct LabelIn {
    @location(0) p0: vec3<f32>,
    @location(1) p1: vec3<f32>,
    @location(2) p2: vec3<f32>,
    @location(3) p3: vec3<f32>,
    @location(4) color: vec4<f32>,
    // Left, top, right and bottom on the sheet; all zero without a picture. The highest bit of
    // the first asks for an `extra.x` of 2.
    @location(5) place: vec4<u32>,
};

@vertex
fn vs_label(@builtin(vertex_index) index: u32, q: LabelIn) -> RecordOut {
    var corners = array<vec3<f32>, 4>(q.p0, q.p1, q.p2, q.p3);
    let x = select(q.place.x & 32767u, q.place.z, index == 1u || index == 2u);
    let y = select(q.place.y, q.place.w, index >= 2u);
    var look = select(0.0, 1.0, any(q.place != vec4<u32>(0u)));
    if q.place.x > 32767u {
        look = 2.0;
    }
    let uv = vec2<f32>(f32(x), f32(y)) / SHEET_SIZE;
    return record(corners[index], uv, q.color, vec2<f32>(look, 0.0));
}
