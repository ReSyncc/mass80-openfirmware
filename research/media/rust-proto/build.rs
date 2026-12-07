//! macOS: compile the MediaRemote read helper (../mediaremote/np_helper.m) into a dylib that
//! /usr/bin/perl loads at run time. arm64 + arm64e so either perl slice can load it. Nothing on other
//! platforms. A shipping m80d would build it the same way (or with the `cc` crate) and sign it with the
//! service's Developer ID.
use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let src = PathBuf::from("../mediaremote/np_helper.m");
    println!("cargo:rerun-if-changed={}", src.display());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("np_helper.dylib");
    let ok = Command::new("clang")
        .args([
            "-fobjc-arc",
            "-O1",
            "-Wall",
            "-dynamiclib",
            "-arch",
            "arm64",
            "-arch",
            "arm64e",
        ])
        .args(["-framework", "Foundation"])
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "clang failed to build np_helper.dylib");
    println!("cargo:rustc-env=M80NP_HELPER_DYLIB={}", out.display());
}
