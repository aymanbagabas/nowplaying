fn main() {
    // The MPRIS backend runs on Linux and the BSDs. Cargo.toml repeats this
    // list for the target dependencies, where a custom cfg is not allowed.
    println!("cargo::rustc-check-cfg=cfg(mpris)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if ["linux", "freebsd", "openbsd", "netbsd", "dragonfly"].contains(&os.as_str()) {
        println!("cargo::rustc-cfg=mpris");
    }
}
