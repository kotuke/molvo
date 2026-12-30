fn main() {
    println!("cargo:rerun-if-changed=src/platform.m");
    println!("cargo:rerun-if-changed=src/screen.m");
    cc::Build::new()
        .file("src/screen.m")
        .file("src/platform.m")
        .flag("-fobjc-arc")
        .flag("-fmodules")
        .compile("platform");
    for framework in [
        "AppKit",
        "ApplicationServices",
        "Carbon",
        "ServiceManagement",
        "AVFoundation",
        "Foundation",
        "CoreGraphics",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
