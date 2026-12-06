//! Link the macOS compiler runtime so ONNX Runtime's CoreML objects resolve
//! `___isPlatformVersionAtLeast` when linking with `-nodefaultlibs`.

use std::path::Path;
use std::process::Command;

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-changed=build.rs");

    let Ok(out) = Command::new("clang").arg("-print-resource-dir").output() else {
        return;
    };
    let resource = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let dir = format!("{resource}/lib/darwin");
    if Path::new(&dir).join("libclang_rt.osx.a").exists() {
        println!("cargo:rustc-link-search=native={dir}");
        println!("cargo:rustc-link-lib=static=clang_rt.osx");
    }
}
