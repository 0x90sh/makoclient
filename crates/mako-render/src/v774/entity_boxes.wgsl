// Comes after entities.wgsl with its vertex entry point made a plain function, `placed` (see
// `shader_source` in entity_boxes.rs): quads and boxes are placed by the same code, because a
// glint is drawn only where its depth equals that of the model under it.

@vertex
fn vs_quad(v: VertexIn) -> VertexOut {
    return placed(v);
}

// One box, `BoxRecord` in entity_boxes.rs.
struct BoxIn {
    @location(0) p0: vec3<f32>,
    @location(1) p1: vec3<f32>,
    @location(2) p2: vec3<f32>,
    @location(3) p3: vec3<f32>,
    @location(4) p4: vec3<f32>,
    @location(5) p5: vec3<f32>,
    @location(6) p6: vec3<f32>,
    @location(7) p7: vec3<f32>,
    // Two faces each: the first and the third corner on the sheet, y in the high half.
    @location(8) cuts_01: vec4<u32>,
    @location(9) cuts_23: vec4<u32>,
    @location(10) cuts_45: vec4<u32>,
    @location(11) shades_0123: vec4<f32>,
    @location(12) shades_45: vec2<f32>,
    @location(13) color: vec4<f32>,
    @location(14) hurt: vec4<f32>,
};

// The corners of the faces, `FACE_POINTS`: four bits each, two faces to a word, the first corner
// lowest.
const POINTS_01: u32 = 0x76452310u;
const POINTS_23: u32 = 0x37516204u;
const POINTS_45: u32 = 0x67320154u;
// The size of the sheet in the parts of a texel the corners are given in.
const SHEET_PARTS: vec2<f32> = vec2<f32>(2048.0 * 16.0, 3968.0 * 16.0);

fn box_point(b: BoxIn, index: u32) -> vec3<f32> {
    let word = select(select(POINTS_01, POINTS_23, index >= 8u), POINTS_45, index >= 16u);
    let point = word >> ((index & 7u) * 4u);
    let far_x = (point & 1u) == 1u;
    let far_y = (point & 2u) == 2u;
    let far_z = (point & 4u) == 4u;
    let near = select(select(b.p0, b.p1, far_x), select(b.p2, b.p3, far_x), far_y);
    let far = select(select(b.p4, b.p5, far_x), select(b.p6, b.p7, far_x), far_y);
    return select(near, far, far_z);
}

@vertex
fn vs_box(@builtin(vertex_index) index: u32, b: BoxIn) -> VertexOut {
    let face = index / 4u;
    let corner = index % 4u;
    let odd = (face & 1u) == 1u;

    let cuts = select(select(b.cuts_01, b.cuts_23, face >= 2u), b.cuts_45, face >= 4u);
    let ends = select(cuts.xy, cuts.zw, odd);
    let across = select(ends.x, ends.y, corner == 1u || corner == 2u) & 0xffffu;
    let down = select(ends.x, ends.y, corner >= 2u) >> 16u;

    let low = select(b.shades_0123.xy, b.shades_0123.zw, face >= 2u);
    let shades = select(low, b.shades_45, face >= 4u);
    let shade = select(shades.x, shades.y, odd);

    var v: VertexIn;
    v.pos = box_point(b, index);
    v.uv = vec2<f32>(f32(across), f32(down)) / SHEET_PARTS;
    v.color = vec4<f32>(b.color.rgb * shade, b.color.a);
    v.hurt = b.hurt;
    var out = placed(v);
    // The inside of a hat, seen through its holes, has the light of the side across from it
    // (`1.21.11-shots-inner`).
    out.behind = select(shades.y, shades.x, odd) / max(shade, 1e-3);
    return out;
}
