fn main() {
    println!("cargo:rerun-if-changed=locales");
    println!("cargo:rerun-if-env-changed=PRISM_NATIVE_GPUI");
    println!("cargo:rustc-check-cfg=cfg(prism_native_gpui)");
    if std::env::var_os("PRISM_NATIVE_GPUI").is_some() {
        println!("cargo:rustc-cfg=prism_native_gpui");
    }
}
