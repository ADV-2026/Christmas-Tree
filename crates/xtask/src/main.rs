//! Build helper (the "xtask" pattern – Cargo has no post-build hook, and a
//! build.rs runs *before* the DLL exists).
//!
//! ```text
//! cargo run -p xtask -- labview            # release DLL for this PC -> LabVIEW\
//! cargo run -p xtask -- labview --x86      # 32-bit DLL (i686-pc-windows-msvc)
//! cargo run -p xtask -- labview --target <triple> [--debug]
//! ```
//! With the alias in `.cargo/config.toml` this is just `cargo labview`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const LIB_NAME: &str = "christmas_tree";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> String {
    "usage: cargo run -p xtask -- labview [--x86 | --target <triple>] [--debug]".into()
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("labview") => {}
        _ => return Err(usage()),
    }

    let mut target: Option<String> = None;
    let mut release = true;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--x86" | "--32" => target = Some("i686-pc-windows-msvc".into()),
            "--target" => target = Some(args.next().ok_or_else(usage)?),
            "--debug" => release = false,
            "--release" => release = true,
            other => return Err(format!("unknown argument `{other}`\n{}", usage())),
        }
    }

    let root = workspace_root();
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());

    // 1. build the DLL
    let mut cmd = Command::new(&cargo);
    cmd.current_dir(&root).args(["build", "-p", "tree-dll"]);
    if release {
        cmd.arg("--release");
    }
    if let Some(t) = &target {
        cmd.args(["--target", t]);
    }
    println!("> {cmd:?}");
    let status = cmd.status().map_err(|e| format!("failed to run cargo: {e}"))?;
    if !status.success() {
        return Err(format!("cargo build failed ({status})"));
    }

    // 2. locate it
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    let mut out_dir = target_dir;
    if let Some(t) = &target {
        out_dir.push(t);
    }
    out_dir.push(if release { "release" } else { "debug" });

    let is_windows = target
        .as_deref()
        .map(|t| t.contains("windows"))
        .unwrap_or(cfg!(windows));
    let file_name = if is_windows {
        format!("{LIB_NAME}.dll")
    } else if target.as_deref().map(|t| t.contains("apple")).unwrap_or(cfg!(target_os = "macos")) {
        format!("lib{LIB_NAME}.dylib")
    } else {
        format!("lib{LIB_NAME}.so")
    };
    let built = out_dir.join(&file_name);
    if !built.exists() {
        return Err(format!("built library not found at {}", built.display()));
    }

    // 3. copy DLL + header into <workspace>/LabVIEW
    let dest_dir = root.join("LabVIEW");
    std::fs::create_dir_all(&dest_dir)
        .map_err(|e| format!("cannot create {}: {e}", dest_dir.display()))?;
    copy(&built, &dest_dir.join(&file_name))?;
    copy(
        &root.join("crates/tree-dll/christmas_tree.h"),
        &dest_dir.join("christmas_tree.h"),
    )?;
    println!("Done: {}", dest_dir.join(&file_name).display());
    Ok(())
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map(|_| ()).map_err(|e| {
        let mut msg = format!("cannot copy {} -> {}: {e}", from.display(), to.display());
        if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) {
            msg.push_str(
                "\nThe file is probably in use: LabVIEW keeps a DLL loaded while a VI that \
                 calls it is open. Close those VIs (or LabVIEW) and run again.",
            );
        }
        msg
    })?;
    println!("copied {} -> {}", from.display(), to.display());
    Ok(())
}

/// crates/xtask -> workspace root
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("xtask must live in <root>/crates/xtask")
        .to_path_buf()
}
