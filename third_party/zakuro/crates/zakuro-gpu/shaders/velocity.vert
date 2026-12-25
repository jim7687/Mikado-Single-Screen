#version 450

// [MIKADO] T121: motion for DLSS. A draw of the top screen's buffer again, its
// vertices as the CPU shaded them now and the frame before, placed as the
// draw placed them; the fragment shader writes where its pixel was.
layout(location = 0) in vec4 now;
layout(location = 1) in vec4 before;

layout(push_constant) uniform Draw {
    // the draw's viewport, x, y, width, height, in the buffer's pixels
    vec4 viewport;
    // depth compared the other way round: z turned over so less is nearer
    int flip_z;
    // [MIKADO] T125: how much of the draw's motion from the frame before
    // this picture shows: all of it, its share of it with pictures in
    // between, or none, when a picture in between already showed it
    float scale;
} draw;

layout(location = 0) out vec4 out_before;

void main() {
    vec4 position = vec4(now.xy, -now.z, now.w);
    if (draw.flip_z != 0) {
        position.z = position.w - position.z;
    }
    gl_Position = position;
    out_before = mix(now, before, draw.scale);
}
