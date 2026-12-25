// [MIKADO] HUD: the bottom screen's picture with what covers it, for its
// pieces to float over the top screen. it reads the buffer the screen is
// drawn in, before the copy to the screen drops its alpha, the way the
// transfer and turning it upright would, into an upright RGBA image whose
// alpha is how much the game drew over each pixel (the colours over black).
// WGSL rather than GLSL for its atomics, which naga's GLSL lacks:
//   glsl2spv float.wgsl float.comp.spv comp

struct Cut {
    // the upright picture's width and height
    size: vec2<i32>,
    // the buffer's width, the row the screen starts at and its height,
    // all scaled; whether the copy turns it over, and the rows it copies
    columns: i32,
    source_row: i32,
    source_height: i32,
    flip: i32,
    rows: i32,
    // a flat colour of the game's panels left out, 0xRRGGBB with bit 24
    // set, or 0, in the picture's rows from the low half to the high one
    key: i32,
    band: i32,
    // whether to mark the cells anything covers
    mark: i32,
}

var<immediate> cut: Cut;
@group(0) @binding(0) var source: texture_storage_2d<rgba8unorm, read>;
@group(0) @binding(1) var picture: texture_storage_2d<rgba8unorm, write>;
// which cells of 2 by 2 of the console's pixels anything covers, a bit each,
// 160 across and 120 down, when the cut marks them
@group(0) @binding(2) var<storage, read_write> cells: array<atomic<u32>>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let at = vec2<i32>(id.xy);
    if (at.x >= cut.size.x || at.y >= cut.size.y) {
        return;
    }
    let x = cut.columns - 1 - at.y;
    var y = at.x;
    if (cut.flip != 0) {
        y = cut.rows - 1 - y;
    }
    let row = cut.source_height - 1 - (cut.source_row + y);
    var drawn = textureLoad(source, vec2<i32>(x, row));
    let banded = at.y >= (cut.band & 0xFFFF) && at.y < (cut.band >> 16u);
    if ((cut.key & 0x1000000) != 0 && banded) {
        let key = vec3<f32>(f32((cut.key >> 16u) & 255), f32((cut.key >> 8u) & 255), f32(cut.key & 255));
        let off = abs(drawn.rgb * 255.0 - key);
        if (max(max(off.r, off.g), off.b) <= 4.0) {
            drawn = vec4<f32>(0.0);
        }
    }
    textureStore(picture, at, drawn);
    // once for each of the console's pixels, in its middle: the marks go to
    // memory the CPU reads, far too slow for every pixel of a large picture
    let one = max(cut.size.x / 320, 1);
    if (cut.mark != 0 && drawn.a > 0.05 && at.x % one == one / 2 && at.y % one == one / 2) {
        let cell = (at.y * 120 / cut.size.y) * 160 + at.x * 160 / cut.size.x;
        atomicOr(&cells[u32(cell) >> 5u], 1u << u32(cell & 31));
    }
}
