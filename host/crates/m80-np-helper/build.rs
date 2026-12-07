//! Builds the macOS now-playing read helper (`objc/np_helper.m`) into `np_helper.dylib` with the
//! system `clang` (`docs/contracts/media/README.md` "The helper", decision M2): universal arm64 /
//! arm64e / x86_64, so either slice of `/usr/bin/perl` can load it. Nothing on other targets.
//! Signing with the Developer ID is packaging's (contract open point 1).

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let src = PathBuf::from("objc/np_helper.m");
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR")).join("np_helper.dylib");
    let status = Command::new("clang")
        .args(["-fobjc-arc", "-O1", "-Wall", "-dynamiclib"])
        .args(["-arch", "arm64", "-arch", "arm64e", "-arch", "x86_64"])
        .args(["-framework", "Foundation"])
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => panic!("clang failed to build np_helper.dylib ({s})"),
        Err(e) => panic!("clang could not be run to build np_helper.dylib: {e}"),
    }
}
