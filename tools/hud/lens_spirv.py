"""[MIKADO] HUD: patches zakuro-gpu's shade.vert.spv so that the vertices it
places move across the window by the depth map's two spare words, as
shade.vert's source has it (`window + depth_map.zw - viewport.xy`).

shade.vert.spv was built with glslang, which isn't set up here, so this adds
the four instructions to the SPIR-V directly: the words loaded, and added to
the window's position after it is rounded. With zero in them nothing changes.
Run it on the unpatched file. Usage:
    py -3 -I tools/hud/lens_spirv.py <in.spv> <out.spv>
"""
import struct
import sys

LOAD, ACCESS, SHUFFLE, FADD, FSUB, FMUL, EXT, CONSTANT, STORE_VIEWPORT = 61, 65, 79, 129, 131, 133, 12, 43, 7
DEPTH_MAP, ROUND_EVEN = 6, 2


def patch(data):
    words = list(struct.unpack("<%dI" % (len(data) // 4), data))
    header, i, code = words[:5], 5, []
    while i < len(words):
        count = words[i] >> 16
        code.append([words[i] & 0xFFFF] + words[i + 1:i + count])
        i += count
    constants = {line[2]: line for line in code if line[0] == CONSTANT}
    rounds = [k for k, line in enumerate(code) if line[0] == EXT and line[4] == ROUND_EVEN]
    assert len(rounds) == 1, "the window's position is rounded once"
    k = rounds[0]
    scaled, moved = code[k + 1], code[k + 2]
    assert scaled[0] == FMUL and scaled[3] == code[k][2] and moved[0] == FSUB and moved[3] == scaled[2]
    # the viewport's own load, what it goes through: same types, same block
    viewport = next(line for line in reversed(code[:k]) if line[0] == ACCESS)
    index = constants[viewport[4]]
    assert index[3] == STORE_VIEWPORT, "the block's member 7 is the viewport"
    load = next(line for line in code if line[0] == LOAD and line[3] == viewport[2])
    six = next(line[2] for line in code if line[0] == CONSTANT and line[1] == index[1] and line[3] == DEPTH_MAP)
    bound = header[3]
    chain, value, pair, total = range(bound, bound + 4)
    header[3] = bound + 4
    vec2 = scaled[1]
    added = [
        [ACCESS, viewport[1], chain, viewport[3], six],
        [LOAD, load[1], value, chain],
        [SHUFFLE, vec2, pair, value, value, 2, 3],
        [FADD, vec2, total, scaled[2], pair],
    ]
    moved[3] = total
    code[k + 2:k + 2] = added
    out = header + [word for line in code for word in [len(line) << 16 | line[0]] + line[1:]]
    return struct.pack("<%dI" % len(out), *out)


if __name__ == "__main__":
    with open(sys.argv[1], "rb") as source:
        patched = patch(source.read())
    with open(sys.argv[2], "wb") as target:
        target.write(patched)
    print("patched", sys.argv[2], len(patched), "bytes")
