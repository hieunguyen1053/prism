fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // Packaging rewrites Homebrew install names relative to Contents/Frameworks.
        println!("cargo:rustc-link-arg=-Wl,-headerpad_max_install_names");
    }
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-env-changed=PRISM_NATIVE_GPUI");
    println!("cargo:rustc-check-cfg=cfg(prism_native_gpui)");
    if std::env::var_os("PRISM_NATIVE_GPUI").is_some() {
        println!("cargo:rustc-cfg=prism_native_gpui");
    }
}
