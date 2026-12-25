// glsl2spv <in.glsl> <out.spv> <vert|frag|comp> [DEFINE[=value]...]
fn main() {
    // spv_check: glsl2spv check <in.spv>
    let a: Vec<String> = std::env::args().collect();
    if a[1] == "check" {
        let data = std::fs::read(&a[2]).expect("read");
        let module = naga::front::spv::parse_u8_slice(&data, &naga::front::spv::Options::default()).unwrap_or_else(|e| { eprintln!("parse: {e:?}"); std::process::exit(1) });
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| { eprintln!("valid: {e:?}"); std::process::exit(1) });
        println!("ok {}", a[2]); return;
    }
    let args: Vec<String> = std::env::args().collect();
    let source = std::fs::read_to_string(&args[1]).expect("read");
    let stage = match args[3].as_str() { "vert" => naga::ShaderStage::Vertex, "frag" => naga::ShaderStage::Fragment, _ => naga::ShaderStage::Compute };
    let mut options = naga::front::glsl::Options::from(stage);
    for define in &args[4..] {
        let (k, v) = define.split_once('=').unwrap_or((define, "1"));
        options.defines.insert(k.to_owned(), v.to_owned());
    }
    let module = if args[1].ends_with(".wgsl") {
        naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| { eprintln!("{}", e.emit_to_string(&source)); std::process::exit(1) })
    } else {
        naga::front::glsl::Frontend::default().parse(&options, &source).unwrap_or_else(|e| { eprintln!("{}", e.emit_to_string(&source)); std::process::exit(1) })
    };
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&module).unwrap_or_else(|e| { eprintln!("{e:?}"); std::process::exit(1) });
    let mut spv_options = naga::back::spv::Options::default();
    spv_options.lang_version = (1, 0);
    let words = naga::back::spv::write_vec(&module, &info, &spv_options, None).expect("spv");
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    std::fs::write(&args[2], bytes).expect("write");
}
