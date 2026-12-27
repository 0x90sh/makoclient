// One box, `BoxInstance` in entity_boxes.rs.
struct BoxIn {
    @location(0) p0: vec3<f32>,
    @location(1) p1: vec3<f32>,
    @location(2) p2: vec3<f32>,
    @location(3) p3: vec3<f32>,
    @location(4) p4: vec3<f32>,
    @location(5) p5: vec3<f32>,
    @location(6) p6: vec3<f32>,
    @location(7) p7: vec3<f32>,
    // Places across the sheet 0 to 3.
    @location(8) u_low: vec4<f32>,
    // Places across 4 and 5, then the first two lines down.
    @location(9) u_high_v: vec4<f32>,
    // The third line down, extra, the lamp's blue.
    @location(10) v_extra_lamp: vec4<f32>,
    @location(11) light_low: vec4<f32>,
    // Lights 4 and 5, the lamp's red and green.
    @location(12) light_high_lamp: vec4<f32>,
    @location(13) color: vec4<f32>,
    @location(14) mirror: f32,
};

// The corners of the six faces, `FACE_POINTS`: four bits each, two faces to a word, the first corner
// lowest.
const POINTS_01: u32 = 0x76452310u;
const POINTS_23: u32 = 0x37516204u;
const POINTS_45: u32 = 0x67320154u;
// Which of the six places across the sheet are the left and right side of each face, four bits
// each: 1 2, 4 5, 0 1, 2 4 in the first word, 1 2, 2 3 in the second.
const SIDES_0123: u32 = 0x42105421u;
const SIDES_45: u32 = 0x3221u;

fn pick(v: vec4<f32>, at: u32) -> f32 {
    let pair = select(v.xz, v.yw, (at & 1u) == 1u);
    return select(pair.x, pair.y, (at & 2u) == 2u);
}

// Selects and constant words instead of indexed arrays: those have to be filled for every vertex,
// and some drivers keep them in memory.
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
    let mirrored = b.mirror > 0.5;
    // A mirrored box swaps its two side faces and turns every face round.
    let swapped = mirrored && (face == 2u || face == 3u);
    let side_face = select(face, 5u - face, swapped);
    let right = (corner == 1u || corner == 2u) != mirrored;
    let sides = select(SIDES_0123, SIDES_45, side_face >= 4u);
    let place = side_face * 2u + select(0u, 1u, right);
    let side = (sides >> ((place & 7u) * 4u)) & 7u;
    let u = select(pick(b.u_low, side), pick(b.u_high_v, side), side >= 4u);
    let light = select(pick(b.light_low, face), pick(b.light_high_lamp, face), face >= 4u);
    var v: f32;
    if face < 4u {
        v = select(b.u_high_v.w, b.v_extra_lamp.x, corner >= 2u);
    } else {
        v = select(b.u_high_v.z, b.u_high_v.w, corner >= 2u);
    }
    let lamp = vec3<f32>(b.light_high_lamp.z, b.light_high_lamp.w, b.v_extra_lamp.w);
    let lit = min(b.color.rgb * light, vec3<f32>(1.0)) * lamp;
    return placed(
        box_point(b, index),
        vec2<f32>(u, v),
        vec4<f32>(lit, b.color.a),
        b.v_extra_lamp.yz,
    );
}
