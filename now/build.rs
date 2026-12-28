use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // The MPRIS backend of the library runs on Linux and the BSDs, and only
    // MPRIS players give artwork as a web address. Cargo.toml repeats this
    // list for the target dependencies, where a custom cfg is not allowed.
    println!("cargo::rustc-check-cfg=cfg(mpris)");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if ["linux", "freebsd", "openbsd", "netbsd", "dragonfly"].contains(&os.as_str()) {
        println!("cargo::rustc-cfg=mpris");
    }
}
