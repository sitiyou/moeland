// One word packs 32 adjacent 2x2 logical cells. Sample before painting UI.
override width: u32;
override height: u32;
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> mask: array<u32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let cols = (width + 1u) / 2u;
    let count = cols * ((height + 1u) / 2u);
    let physical = textureDimensions(source);
    var bits = 0u;
    for (var i=0u; i<32u; i++) {
        let cell = gid.x * 32u + i;
        if (cell >= count) { break; }
        let center = vec2u(cell % cols, cell / cols) * 2u + 1u;
        let pixel = min(center * physical / vec2u(width,height), physical - 1u);
        if (textureLoad(source,pixel,0).a > 0.08) { bits |= (1u << i); }
    }
    if (gid.x < arrayLength(&mask)) { mask[gid.x] = bits; }
}
