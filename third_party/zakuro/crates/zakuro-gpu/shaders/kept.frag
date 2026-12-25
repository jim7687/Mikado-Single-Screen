#version 450

// [MIKADO] HUD: what the window showed last, over the page that comes after
// it while that one is told apart and comes in (backend\mod.rs, Turn).
//   glsl2spv kept.frag kept.frag.spv frag
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 colour;
layout(set = 0, binding = 0) uniform texture2D picture;
layout(set = 0, binding = 1) uniform sampler linear;

layout(push_constant) uniform Kept {
    // the vertex shader's
    vec4 vertex;
    // how much of it still shows
    float left;
} k;

void main() {
    colour = vec4(texture(sampler2D(picture, linear), uv).rgb, 1.0) * k.left;
}
