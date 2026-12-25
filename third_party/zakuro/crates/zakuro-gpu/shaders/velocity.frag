#version 450

// [MIKADO] T121: where the pixel was the frame before, in the buffer's pixels,
// from where it is now.
layout(location = 0) in vec4 before;

layout(push_constant) uniform Draw {
    vec4 viewport;
    int flip_z;
    float scale;
} draw;

layout(location = 0) out vec2 motion;

void main() {
    if (before.w <= 1e-6) {
        motion = vec2(0.0);
        return;
    }
    vec2 was = draw.viewport.xy + (before.xy / before.w * 0.5 + 0.5) * draw.viewport.zw;
    motion = was - gl_FragCoord.xy;
}
