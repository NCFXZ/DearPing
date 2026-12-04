fn main() {
    println!("cargo:rerun-if-changed=src/native.m");
    println!("cargo:rerun-if-changed=src/updater.m");
    println!("cargo:rerun-if-changed=icons/menu-template.png");
    println!("cargo:rerun-if-changed=icons/menu-back-template.png");
    println!("cargo:rerun-if-changed=icons/menu-front-template.png");
    println!("cargo:rerun-if-changed=../tools/export-menu-icon.swift");
    println!("cargo:rerun-if-changed=../../shared/ui/dist");
    let debug = std::env::var("PROFILE").as_deref() == Ok("debug");
    let mut native = cc::Build::new();
    if debug { native.define("DEARPING_DEBUG_SMOKE", None); }
    native.file("src/native.m")
        .file("src/updater.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .flag("-mmacosx-version-min=13.0")
        .compile("dearping_macos_native");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=Carbon");
    println!("cargo:rustc-link-lib=framework=QuartzCore");
    println!("cargo:rustc-link-lib=framework=ServiceManagement");
    println!("cargo:rustc-link-lib=framework=Security");
    println!("cargo:rustc-link-lib=framework=WebKit");
    println!("cargo:rustc-link-lib=framework=IOKit");
    if debug {
        println!("cargo:rerun-if-changed=src/desktop_trace.m");
        cc::Build::new().file("src/desktop_trace.m").flag("-fobjc-arc").flag("-fblocks")
            .flag("-mmacosx-version-min=13.0").compile("dearping_desktop_trace");
        println!("cargo:rerun-if-changed=src/smoke.m");
        cc::Build::new().file("src/smoke.m").flag("-fobjc-arc").flag("-fblocks")
            .flag("-mmacosx-version-min=13.0").compile("dearping_macos_smoke");
        println!("cargo:rustc-link-lib=framework=ImageIO");
        for framework in ["AVFoundation", "CoreVideo", "CoreMedia", "ScreenCaptureKit"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
    tauri_build::build();
}
