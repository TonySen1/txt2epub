use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let res_path = out_dir.join("app.res");

    if let Some(rc) = find_rc() {
        let status = Command::new(&rc)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg("app.rc")
            .current_dir(&assets_dir)
            .status()
            .expect("failed to invoke rc.exe");
        assert!(status.success(), "rc.exe failed with status {status}");
    } else if let Some(windres) = find_in_path("windres.exe") {
        let status = Command::new(&windres)
            .args(["-i", "app.rc", "-O", "coff", "-o"])
            .arg(&res_path)
            .current_dir(&assets_dir)
            .status()
            .expect("failed to invoke windres.exe");
        assert!(status.success(), "windres.exe failed with status {status}");
    } else {
        panic!("neither rc.exe nor windres.exe found to compile assets/app.rc");
    }

    println!("cargo:rustc-link-arg-bin=t2e-app={}", res_path.display());
}

fn find_in_path(exe: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn find_rc() -> Option<PathBuf> {
    if let Some(p) = find_in_path("rc.exe") {
        return Some(p);
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if !kits_bin.is_dir() {
        return None;
    }

    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };

    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits_bin)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    versions.sort();

    for ver_dir in versions.into_iter().rev() {
        let candidate = ver_dir.join(arch).join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    None
}
