// The 1.21.11 terrain, appended to shader.wgsl. Textures are read as measured on the real client
// with a striped test pack (oracle runs 52103816001 and 52105137377): near texels keep hard edges
// that blend over one screen pixel, smaller copies blend smoothly, and holes start at one half.

struct TerrainOutput {
    @builtin(position) clip: vec4<f32>,
    // The place on the texture, 0 to 1.
    @location(0) along: vec2<f32>,
    @location(1) shade: vec3<f32>,
    @location(2) @interpolate(flat) tint: vec3<f32>,
    @location(3) rel: vec3<f32>,
    @location(4) @interpolate(flat) one_sided: f32,
    // The middles of the tile's outer texels in the atlas, as in the tile table.
    @location(5) @interpolate(flat) tile: vec4<f32>,
};

@vertex
fn vs_v774(in: VertexInput) -> TerrainOutput {
    let base = terrain_vertex(in);
    let tile = statics.tiles[in.packed.y & 0xFFFu];
    var out: TerrainOutput;
    out.clip = base.clip;
    out.along = (base.uv0 - tile.xy) / (tile.zw - tile.xy);
    out.shade = base.shade;
    out.tint = base.tint;
    out.rel = base.rel;
    out.one_sided = base.one_sided;
    out.tile = tile;
    return out;
}

fn read_level(texel: vec2<f32>, tile: vec4<f32>, size: vec2<f32>, level: f32) -> vec4<f32> {
    let edge = 0.5 * exp2(level);
    let at = clamp(texel, tile.xy + edge, tile.zw - edge);
    return textureSampleLevel(atlas, atlas_sampler, at / size, level);
}

fn block_texel(along: vec2<f32>, middles: vec4<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(atlas));
    let tile = vec4<f32>(middles.xy * size - 0.5, middles.zw * size + 0.5);
    let texel = mix(tile.xy, tile.zw, along);
    let dx = dpdx(texel);
    let dy = dpdy(texel);
    let width = clamp(
        vec2<f32>(length(vec2<f32>(dx.x, dy.x)), length(vec2<f32>(dx.y, dy.y))),
        vec2<f32>(1e-6),
        vec2<f32>(1.0),
    );
    let border = floor(texel + 0.5);
    let sharp = border + clamp((texel - border) / width, vec2<f32>(-0.5), vec2<f32>(0.5));
    // A copy smaller than one texel does not exist.
    let side = min(tile.z - tile.x, tile.w - tile.y);
    let last = min(f32(textureNumLevels(atlas) - 1u), floor(log2(side) + 0.01));
    let level = clamp(0.5 * log2(max(max(dot(dx, dx), dot(dy, dy)), 1e-12)), 0.0, last);
    // Away from the tile's border the sampler blends both copies in one read.
    let edge = 0.5 * exp2(ceil(level));
    if all(sharp >= tile.xy + edge) && all(sharp <= tile.zw - edge) {
        return textureSampleLevel(atlas, atlas_sampler, sharp / size, level);
    }
    let near = floor(level);
    let color = read_level(sharp, tile, size, near);
    if level == near {
        return color;
    }
    return mix(color, read_level(sharp, tile, size, near + 1.0), level - near);
}

@fragment
fn fs_v774_opaque(in: TerrainOutput) -> @location(0) vec4<f32> {
    let c = block_texel(in.along, in.tile);
    return vec4<f32>(apply_fog(c.rgb * in.tint * in.shade, in.rel), 1.0);
}

@fragment
fn fs_v774_cutout(in: TerrainOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let c = block_texel(in.along, in.tile);
    if c.a < 0.5 || (!front && in.one_sided > 0.5) {
        discard;
    }
    return vec4<f32>(apply_fog(c.rgb * in.tint * in.shade, in.rel), 1.0);
}

@fragment
fn fs_v774_translucent(in: TerrainOutput) -> @location(0) vec4<f32> {
    let c = block_texel(in.along, in.tile);
    return vec4<f32>(apply_fog(c.rgb * in.tint * in.shade, in.rel), c.a);
}
