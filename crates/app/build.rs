use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let workspace = manifest
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let vendor = workspace.join("vendor/windivert-release/WinDivert-2.2.2-A/x64");
    compile_icon_resource(&manifest);

    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());
    let target = env::var("TARGET").unwrap_or_default();

    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(custom) = env::var("CARGO_TARGET_DIR") {
        dirs.push(PathBuf::from(&custom).join(&profile));
        if !target.is_empty() {
            dirs.push(PathBuf::from(&custom).join(&target).join(&profile));
        }
    } else {
        dirs.push(workspace.join("target").join(&profile));
        if !target.is_empty() {
            dirs.push(workspace.join("target").join(&target).join(&profile));
        }
    }

    for file in ["WinDivert.dll", "WinDivert64.sys"] {
        let src = vendor.join(file);
        if !src.exists() {
            println!("cargo:warning=WinDivert file missing: {}", src.display());
            continue;
        }
        for dir in &dirs {
            if dir.exists() {
                let _ = fs::copy(&src, dir.join(file));
            }
        }
    }

    println!("cargo:rerun-if-changed={}", vendor.display());
}

fn compile_icon_resource(manifest: &Path) {
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }
    let assets = manifest.join("assets");
    let script = assets.join("KVARCDPI.rc");
    let icon = assets.join("KVARCDPI.ico");
    println!("cargo:rerun-if-changed={}", script.display());
    println!("cargo:rerun-if-changed={}", icon.display());
    if !script.exists() || !icon.exists() {
        println!("cargo:warning=KVARCDPI icon resource files are missing; continuing without embedded icon");
        return;
    }
    let out_dir = match env::var_os("OUT_DIR") {
        Some(path) => PathBuf::from(path),
        None => {
            println!("cargo:warning=OUT_DIR is unavailable; continuing without embedded icon");
            return;
        }
    };
    let resource = out_dir.join("kvarcdpi.res");
    let result = std::process::Command::new("rc.exe")
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg(&script)
        .current_dir(&assets)
        .status();
    match result {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", resource.display());
        }
        Ok(status) => {
            println!("cargo:warning=rc.exe returned {status}; continuing without embedded icon")
        }
        Err(error) => println!(
            "cargo:warning=Could not run rc.exe ({error}); continuing without embedded icon"
        ),
    }
}
