//! Build script.
//!
//! On macOS it compiles the Vision/ImageIO helper into OUT_DIR and exports its
//! path via HEFTY_HELPER_PATH. Compilation is skipped (with a warning) when no
//! Swift toolchain is present, and the OCR layer then reports an explicit
//! unavailable error rather than faking results. On Windows nothing is built;
//! the OCR adapter boundary returns an explicit unsupported error.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    emit_icons();
    build_macos_helper();
    tauri_build::try_build(tauri_build::Attributes::new()).expect("failed to run tauri-build");
}

/// Regenerate the app icon if the generator or the Swift runtime is available.
///
/// The icon is original work, generated from code in this repository. No
/// reference-application asset is copied.
fn emit_icons() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    println!("cargo:rerun-if-changed=native/icon.swift");
    println!("cargo:rerun-if-changed=native/heifty_helper.swift");

    let src = PathBuf::from("native/icon.swift");
    if !src.exists() {
        return;
    }
    let dst = out_dir.join("icon.icns");
    if dst.exists() {
        return;
    }
    // Compile the generator, then run it. Two steps because icon.swift writes
    // the container itself rather than depending on iconutil or a temporary
    // iconset directory.
    let gen = out_dir.join("icon_generator");
    let compiled = Command::new("swiftc")
        .arg("-O")
        .arg(&src)
        .arg("-o")
        .arg(&gen)
        .status();
    match compiled {
        Ok(s) if s.success() => {}
        Ok(_) => return println!("cargo:warning=icon generator failed to compile; using defaults"),
        Err(e) => {
            return println!("cargo:warning=swiftc unavailable ({e}); skipping icon generation")
        }
    }
    match Command::new(&gen).arg(&dst).status() {
        Ok(s) if s.success() => println!(
            "cargo:warning=generated original app icon at {}",
            dst.display()
        ),
        Ok(_) => println!("cargo:warning=icon generation failed; bundler will use defaults"),
        Err(e) => println!("cargo:warning=icon generator could not run ({e})"),
    }
}

/// The environment variable the Rust OCR layer reads. Kept in sync with
/// `crate::extract::ocr::HELPER_ENV`.
const _: &str = "HEFTY_HELPER_PATH";

#[cfg(target_os = "macos")]
fn build_macos_helper() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let bin = out_dir.join("heifty_helper");
    println!("cargo:rerun-if-changed=native/heifty_helper.swift");
    if bin.exists() {
        println!("cargo:rustc-env=HEFTY_HELPER_PATH={}", bin.display());
        return;
    }
    match Command::new("swiftc")
        .arg("-O")
        .arg("native/heifty_helper.swift")
        .arg("-o")
        .arg(&bin)
        .status()
    {
        Ok(s) if s.success() => {
            println!("cargo:rustc-env=HEFTY_HELPER_PATH={}", bin.display());
        }
        Ok(_) => println!(
            "cargo:warning=native helper build failed; OCR will report an explicit unavailable error"
        ),
        Err(e) => println!("cargo:warning=swiftc unavailable ({e}); OCR will report unavailable"),
    }
}

#[cfg(not(target_os = "macos"))]
fn build_macos_helper() {
    // Non-macOS builds deliberately ship no helper; see src/extract/ocr.rs.
}
