use std::{env, path::PathBuf, process::Command};

fn main() {
    for path in ["master/src", "src/limiter.rs", "app.ico", "app.manifest"] {
        println!("cargo:rerun-if-changed={path}");
    }
    // Compile the dependency-free x64 plugin separately, then embed the exact
    // bytes in the executable. No second Cargo invocation / nested target lock.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("SacredMaster4Rust.dll");
    let target = env::var("TARGET").unwrap();
    assert_eq!(
        target, "x86_64-pc-windows-msvc",
        "Use the Windows x64 MSVC target"
    );
    let status = Command::new(env::var_os("RUSTC").unwrap())
        .args([
            "--crate-name",
            "sacred_master",
            "--crate-type=cdylib",
            "--edition=2024",
            "--target",
            &target,
            "-Copt-level=3",
            "-Cpanic=abort",
            "-Cstrip=symbols",
            "-Clink-arg=/Brepro",
            "master/src/lib.rs",
            "-o",
        ])
        .arg(out)
        .status()
        .expect("rustc for Sacred Master");
    assert!(
        status.success(),
        "Failed to build the bundled Sacred Master plugin"
    );
    winresource::WindowsResource::new()
        .set_icon("app.ico")
        .set_manifest_file("app.manifest")
        .set("ProductName", "Sacred Equalizer")
        .set("FileDescription", "Sacred Equalizer (Rust)")
        .compile()
        .expect("Windows resources");
}
