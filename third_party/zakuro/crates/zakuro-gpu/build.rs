// [MIKADO] T120: builds the bridge to NVIDIA Streamline (dlss/dlss.cpp) on Windows with the vulkan feature. The
// headers are third_party/streamline/include (MIT); the DLLs are loaded at run time, so nothing of NVIDIA's is
// linked in. Elsewhere, or without the headers, the Rust side (src/dlss.rs) says DLSS is unavailable.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(mikado_dlss)");
    println!("cargo:rerun-if-changed=dlss/dlss.cpp");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let vulkan = std::env::var_os("CARGO_FEATURE_VULKAN").is_some();
    let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let include = dir.join("../../../streamline/include");
    if !(windows && vulkan && include.join("sl.h").is_file()) {
        return;
    }
    // [MIKADO] T151: Vulkan's headers, Khronos' own in third_party/vulkan (Apache-2.0 OR MIT): not every MinGW has
    // them (WinLibs doesn't, MSYS2 only with its vulkan-headers package)
    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu");
    let vulkan_include = dir.join("../../../vulkan/include");
    println!("cargo:rerun-if-changed={}", vulkan_include.display());
    if !vulkan_include.join("vulkan/vulkan.h").is_file() {
        println!("cargo:warning=DLSS left out: third_party/vulkan/include is missing");
        return;
    }
    let mut build = cc::Build::new();
    build.include(&vulkan_include);
    build
        .cpp(true)
        .file("dlss/dlss.cpp")
        .include(&include)
        .flag_if_supported("-std=c++17")
        .flag_if_supported("-fno-exceptions")
        .flag_if_supported("-fno-rtti")
        .warnings(false)
        .cpp_link_stdlib(None)
        .compile("mikado_dlss");
    // the C++ runtime linked in statically, so the program needs no MinGW DLL
    if gnu {
        // where the compiler keeps libstdc++.a
        let compiler = cc::Build::new().cpp(true).get_compiler();
        let found = std::process::Command::new(compiler.path()).arg("-print-file-name=libstdc++.a").output();
        if let Ok(out) = found {
            let path = std::path::PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            if let Some(dir) = path.parent().filter(|_| path.is_file()) {
                println!("cargo:rustc-link-search=native={}", dir.display());
            }
        }
        println!("cargo:rustc-link-lib=static=stdc++");
    }
    println!("cargo:rustc-cfg=mikado_dlss");
}

