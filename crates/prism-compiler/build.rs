fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        // The package step relocates Homebrew libraries into Contents/Frameworks.
        println!("cargo:rustc-link-arg=-Wl,-headerpad_max_install_names");
    }
}
