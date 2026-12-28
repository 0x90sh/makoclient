// The 1.21.11 terrain, appended to shader.wgsl. Textures are read as measured on the real client
// with a striped test pack (oracle runs 52103816001 and 52105137377): near texels keep hard edges
// that blend over one screen pixel, smaller copies blend smoothly, and holes start at one half.
//
// The tile table holds the outer texel edges of each tile here. The last entry holds, as powers of
// two, the side of the atlas (x) and the smallest copy there is (y).
//
// Far terrain is made of tiny faces, where every value handed to the pixel shader costs more than
// the texture reads. So the tint is part of the light, and the tile travels in two integers.

struct TerrainOutput {
    @builtin(position) clip: vec4<f32>,
    @location(0) texel: vec2<f32>,
    @location(1) light: vec3<f32>,
    @location(2) rel: vec3<f32>,
    // The corner of the tile, then its side (16 bits), its smallest copy (4), the atlas side (4)
    // and how far a new section has come out of the fog (8).
    @location(3) @interpolate(flat) tile: vec2<u32>,
};

@vertex
fn vs_v774(in: VertexInput) -> TerrainOutput {
    let base = terrain_vertex(in);
    let tile = vec4<u32>(statics.tiles[in.packed.y & 0xFFFu]);
    let info = vec4<u32>(statics.tiles[4095]);
    let side = tile.z - tile.x;
    // A side that is odd cannot be halved again.
    let last = min(info.y, countTrailingZeros(side));
    var out: TerrainOutput;
    out.clip = base.clip;
    out.texel = base.uv0;
    out.light = base.shade * base.tint;
    out.rel = base.rel;
    out.tile = vec2<u32>(tile.x | (tile.y << 16u), side | (last << 16u) | (info.x << 20u)
        | (u32(round(base.shown * 255.0)) << 24u));
    return out;
}

fn shown(packed: vec2<u32>) -> f32 {
    return f32(packed.y >> 24u) / 255.0;
}

fn block_texel(texel: vec2<f32>, packed: vec2<u32>) -> vec4<f32> {
    let first = vec2<f32>(vec2<u32>(packed.x & 0xFFFFu, packed.x >> 16u));
    let end = first + f32(packed.y & 0xFFFFu);
    let size = 1.0 / f32(1u << ((packed.y >> 20u) & 0xFu));
    let dx = dpdx(texel);
    let dy = dpdy(texel);
    let width = sqrt(max(dx * dx + dy * dy, vec2<f32>(1e-12)));
    let border = floor(texel + 0.5);
    let sharp = border + clamp((texel - border) / width, vec2<f32>(-0.5), vec2<f32>(0.5));
    let steps = max(dot(dx, dx), dot(dy, dy));
    // Near faces, most of the picture, read the texture itself.
    if steps <= 1.0 {
        let at = clamp(sharp, first + 0.5, end - 0.5);
        return textureSampleLevel(atlas, atlas_sampler, at * size, 0.0);
    }
    let last = f32((packed.y >> 16u) & 0xFu);
    let level = min(0.5 * log2(steps), last);
    let far = ceil(level);
    let far_edge = 0.5 * exp2(far);
    let at = clamp(sharp, first + far_edge, end - far_edge);
    // Away from the tile's border the sampler blends both copies in one read.
    if all(at == sharp) || level == far {
        return textureSampleLevel(atlas, atlas_sampler, at * size, level);
    }
    let near_edge = 0.5 * far_edge;
    let near_at = clamp(sharp, first + near_edge, end - near_edge);
    return mix(
        textureSampleLevel(atlas, atlas_sampler, near_at * size, far - 1.0),
        textureSampleLevel(atlas, atlas_sampler, at * size, far),
        level - far + 1.0,
    );
}

@fragment
fn fs_v774_opaque(in: TerrainOutput) -> @location(0) vec4<f32> {
    let c = block_texel(in.texel, in.tile);
    return vec4<f32>(apply_fog(faded(c.rgb * in.light, shown(in.tile)), in.rel), 1.0);
}

// Less than this can't be seen in the picture.
const CLEAR: f32 = 0.5 / 255.0;

// Every 1.21.11 face is one-sided: the pipeline leaves out the backs.
@fragment
fn fs_v774_cutout(in: TerrainOutput) -> @location(0) vec4<f32> {
    let c = block_texel(in.texel, in.tile);
    if c.a < 0.5 {
        discard;
    }
    return vec4<f32>(apply_fog(faded(c.rgb * in.light, shown(in.tile)), in.rel), 1.0);
}

@fragment
fn fs_v774_translucent(in: TerrainOutput) -> @location(0) vec4<f32> {
    let c = block_texel(in.texel, in.tile);
    // Clouds and rain show through the clear pixels of glass, which must not count as in front.
    if c.a < CLEAR {
        discard;
    }
    return vec4<f32>(apply_fog(faded(c.rgb * in.light, shown(in.tile)), in.rel), c.a);
}
