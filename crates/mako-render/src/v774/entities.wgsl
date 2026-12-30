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
@group(0) @binding(1) var sheet: texture_2d<f32>;
@group(0) @binding(2) var sheet_sampler: sampler;
@group(0) @binding(3) var<uniform> fog: Fog;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) hurt: vec4<f32>,
    @location(4) behind: f32,
};

struct VertexOut {
    @invariant @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) rel: vec3<f32>,
    // The hit colour, and how much of it goes over the texel.
    @location(3) hit: vec4<f32>,
    // How much brighter the face is from behind, where it is lit as if it looked at the viewer.
    @location(4) @interpolate(flat) behind: f32,
};

const HURT_MIX: f32 = 0.3;
// How far a flashing TNT is mixed toward white (`primed::FLASH_MIX`).
const FLASH_MIX: f32 = 0.755;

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

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = frame.view_proj * vec4<f32>(v.pos - frame.origin.xyz, 1.0);
    out.uv = v.uv;
    out.color = v.color;
    // A hurt entity's hit colour goes over the shaded texel: it is dimmed by the light, but a
    // face turned from the light gets as much of it as any other (`1.21.11-shots-flash4`).
    // A mark of a half is the white flash of a primed TNT. The mark is one per face.
    let white = v.hurt.a > 0.25 && v.hurt.a < 0.75;
    let flash = select(saturate(fog.hit.w * HURT_MIX) * v.hurt.a, FLASH_MIX, white);
    out.hit = vec4<f32>(select(fog.hit.rgb, vec3<f32>(1.0), white) * v.hurt.rgb, flash);
    out.rel = v.pos - frame.origin.xyz - fog.eye_start.xyz;
    out.behind = v.behind;
    return out;
}

// The sheet has one mip level and a nearest sampler, so level 0 is all there is to read.
@fragment
fn fs_main(v: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(sheet, sheet_sampler, v.uv, 0.0);
    // An alpha of 2 marks a solid layer (a cape): its clear texels are drawn too.
    // An alpha past 3 is 4 more than that of a see-through layer, which is drawn however faint.
    let layer = v.color.a > 3.0;
    let solid = v.color.a > 1.5 && !layer;
    // An alpha of 1.25 marks an item, whose faces are not seen from behind.
    let one_sided = v.color.a > 1.1 && v.color.a < 1.4;
    let alpha = select(select(v.color.a, 1.0, solid || one_sided), v.color.a - 4.0, layer);
    let coverage = select(texel.a, 1.0, solid);
    // Black vertices are a ground shadow, which may be fainter than the cutoff.
    let shadow = v.color.r + v.color.g + v.color.b == 0.0;
    if (one_sided && !front
        || coverage * alpha < 0.1 && !((shadow || layer) && coverage >= 0.5)) {
        discard;
    }
    let light = v.color.rgb * select(v.behind, 1.0, front);
    let shaded = mix(texel.rgb * light, v.hit.rgb, v.hit.a);
    let f = fog_at(v.rel);
    return vec4<f32>(mix(shaded, fog.color_end.rgb, f), coverage * alpha);
}

// The hull mask: depth only, so nothing is discarded and the colour is not written.
@fragment
fn fs_mask() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

// The mask of a glowing entity's outline, in the outline's colour. It has the holes of the texture.
@fragment
fn fs_glowing(v: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let texel = textureSample(sheet, sheet_sampler, v.uv);
    // An alpha of 2 marks a solid layer, one of 0 a block, whose faces are seen from the front.
    if ((v.color.a < 1.5 && texel.a < 0.1) || (v.color.a < 0.5 && !front)) {
        discard;
    }
    return vec4<f32>(v.color.rgb, 1.0);
}

// The enchantment glint: v.uv holds glint tiles (turned and moved on the CPU), v.color.xy the
// sheet position of the glint texture and v.color.z the Glint Strength option. The product of the
// texel with itself is added onto what is behind it.
const GLINT_TILE: vec2<f32> = vec2<f32>(64.0 / 2048.0, 64.0 / 3968.0);

@fragment
fn fs_glint(v: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(sheet, sheet_sampler, v.color.xy + fract(v.uv) * GLINT_TILE, 0.0);
    let c = texel.rgb * v.color.z;
    let f = fog_at(v.rel);
    return vec4<f32>(c * c * (1.0 - f), 1.0);
}

// The charge around a creeper: v.uv in textures, v.color the sheet position and size of the texture. The
// glow around a hat is added in the same way, with less of its texture in v.behind; a charge has 1 there.
@fragment
fn fs_charge(v: VertexOut) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(sheet, sheet_sampler, v.color.xy + fract(v.uv) * v.color.zw, 0.0);
    if texel.a < 0.1 {
        discard;
    }
    let f = fog_at(v.rel);
    return vec4<f32>(texel.rgb * (0.5 * v.behind) * (1.0 - f), 0.0);
}
