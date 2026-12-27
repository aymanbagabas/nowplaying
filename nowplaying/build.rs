use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    // The MPRIS backend runs on Linux and the BSDs. Cargo.toml repeats this
    // list for the target dependencies, where a custom cfg is not allowed.
    println!("cargo::rustc-check-cfg=cfg(mpris)");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if ["linux", "freebsd", "openbsd", "netbsd", "dragonfly"].contains(&os.as_str()) {
        println!("cargo::rustc-cfg=mpris");
    }
    if os == "macos" {
        build_adapter();
    }
}

/// Compiles the mediaremote-adapter submodule into the dylib that the macOS
/// backend embeds and loads through `/usr/bin/perl`.
fn build_adapter() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=mediaremote-adapter");
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");

    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("mediaremote-adapter");
    if !root.join("bin/mediaremote-adapter.pl").is_file() {
        panic!("mediaremote-adapter: the submodule is missing; run `git submodule update --init`");
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("MediaRemoteAdapter");
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => panic!("mediaremote-adapter: unsupported macOS architecture {other}"),
    };

    let mut sources = Vec::new();
    for dir in ["src/adapter", "src/private", "src/utility"] {
        sources.extend(objc_sources(&root.join(dir)));
    }
    sources.sort();

    let mut clang = Command::new("xcrun");
    clang
        .args(["clang", "-dynamiclib", "-fobjc-arc", "-fvisibility=default"])
        .args(["-arch", arch])
        .arg(format!("-mmacosx-version-min={}", deployment_target()))
        .arg(format!("-I{}", root.join("include").display()))
        .arg(format!("-I{}", root.join("src").display()))
        .args(["-framework", "Foundation"])
        .args(["-framework", "AppKit"])
        .args(["-framework", "UniformTypeIdentifiers"])
        .args(&sources)
        // Without a fixed install name, the dylib holds the absolute output
        // path, so the content hash would change with the build directory.
        .args([
            "-install_name",
            "@rpath/MediaRemoteAdapter.framework/MediaRemoteAdapter",
        ])
        .arg("-o")
        .arg(&out);
    run(
        clang,
        "xcrun clang (install the Xcode command line tools with `xcode-select --install`)",
    );

    let mut codesign = Command::new("codesign");
    codesign.args(["--force", "--sign", "-"]).arg(&out);
    run(codesign, "codesign");

    // The backend extracts the adapter to a directory named after this
    // hash, so that different versions never share one directory.
    let mut hash = Fnv::default();
    hash.write(&std::fs::read(&out).unwrap());
    hash.write(&std::fs::read(root.join("bin/mediaremote-adapter.pl")).unwrap());
    println!("cargo::rustc-env=NOWPLAYING_ADAPTER_HASH={:016x}", hash.0);
}

fn objc_sources(dir: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("{}: {err}", dir.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "m"))
}

/// The deployment target of the Rust code, at least macOS 11, where the
/// UniformTypeIdentifiers framework that the adapter links first appeared.
fn deployment_target() -> String {
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let target = env::var("TARGET").unwrap();
    let output = Command::new(rustc)
        .args(["--print", "deployment-target", "--target", &target])
        .output()
        .ok()
        .filter(|output| output.status.success());
    let version = output
        .as_ref()
        .and_then(|output| std::str::from_utf8(&output.stdout).ok())
        .and_then(|text| text.trim().strip_prefix("MACOSX_DEPLOYMENT_TARGET="))
        .unwrap_or("11.0")
        .to_owned();
    let major: u32 = version
        .split('.')
        .next()
        .and_then(|m| m.parse().ok())
        .unwrap_or(0);
    if major < 11 { "11.0".into() } else { version }
}

fn run(mut command: Command, name: &str) {
    let output = command
        .output()
        .unwrap_or_else(|err| panic!("mediaremote-adapter: cannot run {name}: {err}"));
    if !output.status.success() {
        panic!(
            "mediaremote-adapter: {name} failed with {}\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }
}

/// FNV-1a, which is stable across Rust versions, unlike `DefaultHasher`.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}
