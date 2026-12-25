"""[MIKADO] HUD: patches zakuro-gpu's raster fragment shaders (raster.frag.spv,
raster_depth.frag.spv) so that a draw the CPU marks lifts its dark text light.

The marker is the Draw uniform block's tev[1].y, a spare word that
raster/hardware.rs sets for draws from a lifted texture while the bottom screen
floats. A marked draw's written colour has every dark, unsaturated pixel
(max channel under DARK, max - min under GREY) turned to LIGHT - value, so the
game's near-black menu text, drawn for a light grey backdrop that floating
leaves out, reads light over the dark scene. Coloured text (green, orange) is
left alone.

No GLSL compiler is set up here (naga can't read raster.frag), so this edits the
SPIR-V directly: before main's last store to out_color it adds the test and
selects, and the store takes the result. Run it on the unpatched files, kept in backup/lift. Usage:
    py -3 -I tools/hud/lift_spirv.py <in.spv> <out.spv>
"""
import struct
import sys

DARK, GREY, LIGHT = 0.45, 0.10, 0.94

OP_NAME, OP_EXT_IMPORT, OP_EXT_INST = 5, 11, 12
OP_TYPE_BOOL, OP_TYPE_INT, OP_TYPE_FLOAT, OP_TYPE_VECTOR = 20, 21, 22, 23
OP_TYPE_POINTER, OP_CONSTANT, OP_FUNCTION, OP_LOAD, OP_STORE = 32, 43, 54, 61, 62
OP_VARIABLE, OP_DECORATE, OP_ACCESS_CHAIN = 59, 71, 65
OP_COMPOSITE_CONSTRUCT, OP_COMPOSITE_EXTRACT = 80, 81
OP_FSUB, OP_LOGICAL_AND, OP_SELECT, OP_INOT_EQUAL, OP_FORD_LESS = 131, 167, 169, 171, 184
DEC_LOCATION, DEC_BINDING, DEC_SET = 30, 33, 34
UNIFORM, OUTPUT = 2, 3
FMIN, FMAX = 37, 40


def string(words):
    raw = b"".join(struct.pack("<I", w) for w in words)
    return raw.split(b"\0", 1)[0].decode()


def encode_string(text):
    raw = text.encode() + b"\0"
    raw += b"\0" * (-len(raw) % 4)
    return list(struct.unpack("<%dI" % (len(raw) // 4), raw))


def patch(data):
    words = list(struct.unpack("<%dI" % (len(data) // 4), data))
    header, body = words[:5], words[5:]
    insts = []
    i = 0
    while i < len(body):
        count, op = body[i] >> 16, body[i] & 0xFFFF
        insts.append([op] + body[i + 1:i + count])
        i += count
    bound = header[3]

    def new_id():
        nonlocal bound
        bound += 1
        return bound - 1

    names, bindings, sets, locations, outputs = {}, {}, {}, {}, set()
    glsl = types_bool = type_uint = type_float = type_vec4 = None
    pointers = {}
    var_types = {}
    for inst in insts:
        op, args = inst[0], inst[1:]
        if op == OP_NAME:
            names[string(args[1:])] = args[0]
        elif op == OP_EXT_IMPORT and string(args[1:]) == "GLSL.std.450":
            glsl = args[0]
        elif op == OP_DECORATE and args[1] == DEC_BINDING:
            bindings[args[0]] = args[2]
        elif op == OP_DECORATE and args[1] == DEC_LOCATION:
            locations[args[0]] = args[2]
        elif op == OP_DECORATE and args[1] == DEC_SET:
            sets[args[0]] = args[2]
        elif op == OP_TYPE_BOOL:
            types_bool = args[0]
        elif op == OP_TYPE_INT and args[1:] == [32, 0]:
            type_uint = args[0]
        elif op == OP_TYPE_FLOAT and args[1] == 32:
            type_float = args[0]
        elif op == OP_TYPE_POINTER:
            pointers[args[0]] = (args[1], args[2])
        elif op == OP_VARIABLE:
            var_types[args[1]] = args[0]
            if args[2] == OUTPUT:
                outputs.add(args[1])
    for inst in insts:
        if inst[0] == OP_TYPE_VECTOR and inst[2] == type_float and inst[3] == 4:
            type_vec4 = inst[1]
    # out_color, the output at location 0 (the names are stripped)
    out_color = next(v for v in outputs if locations.get(v) == 0)
    draw = next(v for v, b in bindings.items() if b == 3 and sets.get(v, 0) == 0 and pointers.get(var_types.get(v), (None,))[0] == UNIFORM)
    assert None not in (glsl, type_uint, type_float, type_vec4), "types missing"

    # the declarations added before the first function
    decls = []
    if types_bool is None:
        types_bool = new_id()
        decls.append([OP_TYPE_BOOL, types_bool])
    ptr_uint = new_id()
    decls.append([OP_TYPE_POINTER, ptr_uint, UNIFORM, type_uint])

    def const_uint(value):
        cid = new_id()
        decls.append([OP_CONSTANT, type_uint, cid, value])
        return cid

    def const_float(value):
        cid = new_id()
        decls.append([OP_CONSTANT, type_float, cid, struct.unpack("<I", struct.pack("<f", value))[0]])
        return cid

    c0, c1 = const_uint(0), const_uint(1)
    dark, grey, light = const_float(DARK), const_float(GREY), const_float(LIGHT)

    # main's last store to out_color
    store_at = max(n for n, inst in enumerate(insts) if inst[0] == OP_STORE and inst[1] == out_color)
    written = insts[store_at][2]
    code = []

    def emit(op, result_type, *args):
        rid = new_id()
        code.append([op, result_type, rid] + list(args))
        return rid

    flag_ptr = emit(OP_ACCESS_CHAIN, ptr_uint, draw, c0, c1, c1)
    flag = emit(OP_LOAD, type_uint, flag_ptr)
    on = emit(OP_INOT_EQUAL, types_bool, flag, c0)
    r, g, b, a = (emit(OP_COMPOSITE_EXTRACT, type_float, written, k) for k in range(4))
    hi = emit(OP_EXT_INST, type_float, glsl, FMAX, emit(OP_EXT_INST, type_float, glsl, FMAX, r, g), b)
    lo = emit(OP_EXT_INST, type_float, glsl, FMIN, emit(OP_EXT_INST, type_float, glsl, FMIN, r, g), b)
    unsaturated = emit(OP_FORD_LESS, types_bool, emit(OP_FSUB, type_float, hi, lo), grey)
    darkish = emit(OP_FORD_LESS, types_bool, hi, dark)
    lift = emit(OP_LOGICAL_AND, types_bool, on, emit(OP_LOGICAL_AND, types_bool, unsaturated, darkish))
    lifted = [emit(OP_SELECT, type_float, lift, emit(OP_FSUB, type_float, light, c), c) for c in (r, g, b)]
    result = emit(OP_COMPOSITE_CONSTRUCT, type_vec4, *lifted, a)
    insts[store_at][2] = result
    insts[store_at:store_at] = code

    first_function = next(n for n, inst in enumerate(insts) if inst[0] == OP_FUNCTION)
    insts[first_function:first_function] = decls

    header[3] = bound
    out = list(header)
    for inst in insts:
        out.append((len(inst) << 16) | inst[0])
        out.extend(inst[1:])
    return struct.pack("<%dI" % len(out), *out)


if __name__ == "__main__":
    data = open(sys.argv[1], "rb").read()
    open(sys.argv[2], "wb").write(patch(data))
    print("patched", sys.argv[1], "->", sys.argv[2])
