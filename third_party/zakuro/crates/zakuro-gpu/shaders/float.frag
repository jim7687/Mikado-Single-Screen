#version 450

// [MIKADO] HUD: a piece of the bottom screen floating over the top one, from
// the picture float.wgsl makes: what the game drew, its colours over black
// and its alpha how much covers each pixel, with a soft shadow under it so
// it reads over any scene, faded in as the layout comes up.
//   glsl2spv float.frag float.frag.spv frag
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 colour;
layout(set = 0, binding = 0) uniform texture2D picture;
layout(set = 0, binding = 1) uniform sampler linear;
// what the game drew over the split, when the bottom screen splits
layout(set = 0, binding = 2) uniform texture2D over;

layout(push_constant) uniform Float {
    // the vertex shader's
    vec4 vertex;
    // where the window rectangle samples the picture, its corner and size
    vec4 area;
    // the piece's part of the picture, inset half a texel: nothing outside
    vec4 bounds;
    // one pixel of the console's screen in the picture
    vec2 texel;
    // how far the piece has faded in, and how dark its shadow and backing
    float opacity;
    float shadow;
    float backing;
    float dense;
    // the layer the piece shows: 0 all, 1 under the split, 2 over it; and
    // whether there is anything over it
    float layer;
    float split;
    // the colour the game fades its screen to, and how far
    vec4 veil;
    // a bar: where across the picture its end begins to fade, where it is
    // gone, and 1 (0, no bar)
    vec4 ends;
} f;

vec4 at(vec2 p) {
    if (p.x < f.bounds.x || p.y < f.bounds.y || p.x > f.bounds.z || p.y > f.bounds.w) {
        return vec4(0.0);
    }
    vec4 under = f.layer > 1.5 ? vec4(0.0) : texture(sampler2D(picture, linear), p);
    if (f.split < 0.5 || (f.layer > 0.5 && f.layer < 1.5)) {
        return under;
    }
    vec4 above = texture(sampler2D(over, linear), p);
    return above + under * (1.0 - above.a);
}

// [MIKADO] HUD: what the game drew over a pixel of the window: one sample
// where the piece is drawn as big as its picture or bigger, else the mean of
// a few spread over the picture's pixels the window's pixel covers, no more
// than a pixel and a half apart (up to 4 by 4), so a piece drawn smaller than
// its picture (drawn at up to nine times the console's size) keeps its thin
// lines and text instead of shimmering. reach is how far across the picture
// the window's pixel goes, worked out before any branch.
vec4 covering(vec2 p, vec2 reach) {
    vec2 size = vec2(textureSize(sampler2D(picture, linear), 0));
    vec2 taps = clamp(ceil(reach * size / 1.5), vec2(1.0), vec2(4.0));
    if (taps.x * taps.y < 1.5) {
        return at(p);
    }
    vec2 apart = reach / taps;
    vec4 sum = vec4(0.0);
    for (int y = 0; y < 4; y++) {
        for (int x = 0; x < 4; x++) {
            if (float(x) < taps.x && float(y) < taps.y) {
                sum += at(p + (vec2(float(x), float(y)) + 0.5 - taps * 0.5) * apart);
            }
        }
    }
    return sum / (taps.x * taps.y);
}

void main() {
    vec2 p = f.area.xy + uv * f.area.zw;
    vec2 reach = max(abs(dFdx(p)), abs(dFdy(p)));
    vec4 drawn = covering(p, reach);
    // what the game blends half over its backdrop, its panels, is made
    // denser with darkness behind it, so it reads over a bright scene
    float dense = 1.0 - (1.0 - drawn.a) * (1.0 - drawn.a);
    drawn.a = mix(drawn.a, dense, f.dense);
    // the shadow: what covers the pixels a little up and left, blurred
    float cover = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            cover += at(p - f.texel * 1.5 + vec2(float(x), float(y)) * f.texel).a;
        }
    }
    float shade = clamp(cover / 9.0, 0.0, 1.0) * f.shadow;
    // a dark backing over the piece's part, its edges feathered, for panels
    // that need one to read over a bright scene
    vec2 inside = min(p - f.bounds.xy, f.bounds.zw - p) / (f.texel * 6.0);
    float edge = min(inside.x, inside.y);
    // a bar's are sharp but for its end, over which all of it fades
    bool bar = f.ends.z > 0.5;
    float left = bar ? clamp((f.ends.y - p.x) / (f.ends.y - f.ends.x), 0.0, 1.0) : 1.0;
    float back = (bar ? step(0.0, edge) : clamp(edge, 0.0, 1.0)) * f.backing;
    float under = max(shade, back);
    vec4 shown = (drawn + vec4(0.0, 0.0, 0.0, under) * (1.0 - drawn.a)) * left;
    // the fade: over what is there, its gaps staying gaps
    shown.rgb = mix(shown.rgb, f.veil.rgb * shown.a, f.veil.a);
    colour = shown * f.opacity;
}
