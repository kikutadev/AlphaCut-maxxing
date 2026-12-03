//! Build script: embeds the Windows icon resource (`assets/app.rc`, which
//! pulls in `assets/icon.ico`) into the `alphacut-desktop` and `alphacut`
//! executables with zero external build crates.
//!
//! Resource compiler discovery order: `llvm-rc` on `PATH` (probed with
//! `--version`), `C:\Program Files\LLVM\bin\llvm-rc.exe`, `rc.exe` on `PATH`,
//! then the highest sorted Windows SDK `rc.exe` under
//! `C:\Program Files (x86)\Windows Kits\10\bin\*\x64`.
//!
//! Every failure path only prints a `cargo::warning` and returns cleanly, so
//! builds on minimal toolchains still succeed (just without the icon).

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=assets/app.rc");
    println!("cargo::rerun-if-changed=assets/icon.ico");

    if env::var_os("CARGO_CFG_TARGET_OS").as_deref() != Some(OsStr::new("windows")) {
        return;
    }

    let manifest_dir = match env::var_os("CARGO_MANIFEST_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };
    let rc_file = manifest_dir.join("assets").join("app.rc");
    if !rc_file.is_file() {
        println!(
            "cargo::warning=assets/app.rc is missing; building without the embedded Windows icon"
        );
        return;
    }

    let out_dir = match env::var_os("OUT_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => return,
    };
    let res = out_dir.join("app.res");

    let Some(compiler) = find_resource_compiler() else {
        println!(
            "cargo::warning=no resource compiler found (llvm-rc or rc.exe); building without the embedded Windows icon"
        );
        return;
    };

    match Command::new(&compiler)
        .arg("/FO")
        .arg(&res)
        .arg(&rc_file)
        .status()
    {
        Ok(status) if status.success() => {
            println!(
                "cargo::rustc-link-arg-bin=alphacut-desktop={}",
                res.display()
            );
            println!("cargo::rustc-link-arg-bin=alphacut={}", res.display());
        }
        Ok(status) => println!(
            "cargo::warning={} exited with {status}; building without the embedded Windows icon",
            compiler.display()
        ),
        Err(error) => println!(
            "cargo::warning=failed to run {}: {error}; building without the embedded Windows icon",
            compiler.display()
        ),
    }
}

/// Locates a Windows resource compiler in the documented order.
fn find_resource_compiler() -> Option<PathBuf> {
    if llvm_rc_prints_version("llvm-rc") {
        return Some(PathBuf::from("llvm-rc"));
    }
    let bundled_llvm = PathBuf::from(r"C:\Program Files\LLVM\bin\llvm-rc.exe");
    if bundled_llvm.is_file() {
        return Some(bundled_llvm);
    }
    if let Some(rc) = find_on_path("rc.exe") {
        return Some(rc);
    }
    newest_windows_kit_rc()
}

/// Probes `llvm-rc` with `--version`, swallowing all of its output.
fn llvm_rc_prints_version(program: &str) -> bool {
    matches!(
        Command::new(program).arg("--version").output(),
        Ok(output) if output.status.success()
    )
}

/// Finds an executable by bare name anywhere on `PATH`.
fn find_on_path(executable: &str) -> Option<PathBuf> {
    let search_path = env::var_os("PATH")?;
    env::split_paths(&search_path)
        .map(|directory| directory.join(executable))
        .find(|candidate| candidate.is_file())
}

/// Returns the `rc.exe` path from the newest numeric Windows SDK version directory.
fn newest_windows_kit_rc() -> Option<PathBuf> {
    let kits_bin = PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = fs::read_dir(&kits_bin)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|directory| directory.join("x64").join("rc.exe").is_file())
        .collect();
    versions.sort_by_key(|directory| (parse_sdk_version(directory), directory.clone()));
    versions
        .pop()
        .map(|directory| directory.join("x64").join("rc.exe"))
}

/// Parses dotted numeric Windows SDK directory names (`10.0.22621.0`) for sorting.
fn parse_sdk_version(path: &Path) -> Option<Vec<u32>> {
    let name = path.file_name()?.to_str()?;
    if name.is_empty() {
        return None;
    }
    name.split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()
}
