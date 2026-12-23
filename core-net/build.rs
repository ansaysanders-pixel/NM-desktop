fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let native = std::path::Path::new("../windows/native");
    let mut build = cc::Build::new();
    let static_crt = std::env::var("CARGO_CFG_TARGET_FEATURE").unwrap_or_default().split(',').any(|feature| feature == "crt-static");
    // Keep pixel conversion fast even when the Rust diagnostic binaries use the dev profile.
    build.cpp(true).static_crt(static_crt).opt_level(2).flag_if_supported("/std:c++17").flag_if_supported("/EHsc").flag_if_supported("/utf-8");
    for name in ["capture.cpp", "encoder.cpp", "decoder.cpp", "renderer.cpp", "viewer.cpp", "input.cpp"] {
        let file = native.join(name);
        println!("cargo:rerun-if-changed={}", file.display());
        build.file(file);
    }
    for name in ["capture.h", "encoder.h", "decoder.h", "renderer.h", "viewer.h", "input.h"] {
        println!("cargo:rerun-if-changed={}", native.join(name).display());
    }
    build.compile("nm_windows_media");
    for lib in ["d3d11", "dxgi", "mfplat", "mfuuid", "mf", "ole32", "oleaut32", "runtimeobject", "user32", "gdi32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
}
