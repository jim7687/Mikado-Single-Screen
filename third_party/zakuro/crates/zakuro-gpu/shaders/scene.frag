#version 450

// [MIKADO] HUD: the top screen's scene by itself, behind a page laid out
// anew (HudScene): dimmed or blurred, and darker towards the left when
// something lies there. its shift is drawn into it, see hud::parts::set_lens.
//   glsl2spv scene.frag scene.frag.spv frag
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 colour;
layout(set = 0, binding = 0) uniform texture2D picture;
layout(set = 0, binding = 1) uniform sampler linear;
// the same, each pixel the mean of 2 by 2 of the console's
layout(set = 0, binding = 2) uniform texture2D small;

layout(push_constant) uniform Scene {
    // the vertex shader's
    vec4 vertex;
    // how bright it is, and how far it is blurred, in the console's pixels
    float bright;
    float blur;
    // how much darker its left edge is, and how far across that reaches
    float shade;
    float reach;
    // how much closer it is, its top right corner staying
    float closer;
    // a painting's own edge, moved in from the left, and how far down it is
    // mirrored from there, below the place's name
    float edge;
    float head;
    // the colour the game fades it to, and how far
    vec4 veil;
} s;

// a place in the picture, mirrored back in past its edges.
vec2 inside(vec2 p) {
    if (p.x < s.edge && p.y > s.head) p.x = 2.0 * s.edge - p.x;
    return 1.0 - abs(1.0 - abs(p));
}

// the picture as sharp as the window shows it: the mean of all its pixels a
// pixel of the window covers.
vec3 sharp(vec2 p, vec2 reach) {
    vec2 size = vec2(textureSize(sampler2D(picture, linear), 0));
    vec2 taps = clamp(ceil(reach * size), vec2(1.0), vec2(4.0));
    vec2 apart = reach / taps;
    vec3 sum = vec3(0.0);
    for (int y = 0; y < 4; y++) {
        for (int x = 0; x < 4; x++) {
            if (float(x) < taps.x && float(y) < taps.y) {
                sum += texture(sampler2D(picture, linear), inside(p + (vec2(float(x), float(y)) + 0.5 - taps * 0.5) * apart)).rgb;
            }
        }
    }
    return sum / (taps.x * taps.y);
}

vec3 blurred(vec2 p) {
    vec2 apart = vec2(s.blur) / 3.0 / vec2(400.0, 240.0);
    vec4 sum = vec4(0.0);
    for (int y = -4; y <= 4; y++) {
        for (int x = -4; x <= 4; x++) {
            float weight = exp(-float(x * x + y * y) / 9.0);
            sum += vec4(texture(sampler2D(small, linear), inside(p + vec2(float(x), float(y)) * apart)).rgb, 1.0) * weight;
        }
    }
    return sum.rgb / sum.a;
}

void main() {
    vec2 at = vec2(1.0 - (1.0 - uv.x) / s.closer, uv.y / s.closer);
    vec2 reach = max(abs(dFdx(at)), abs(dFdy(at)));
    vec3 shown = s.blur > 0.0 ? blurred(at) : sharp(at, reach);
    float across = clamp(uv.x / max(s.reach, 0.001), 0.0, 1.0);
    float shade = s.shade * (1.0 - across * across * (3.0 - 2.0 * across));
    // a grain finer than one step of a channel, so a dim blur has no bands
    float grain = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5;
    colour = vec4(mix(shown * s.bright * (1.0 - shade), s.veil.rgb, s.veil.a) + grain / 255.0, 1.0);
}
