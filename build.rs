//! Builds the Blood core, links it, and gives the Windows executable its icon.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    // Blood has no static libraries for Windows, so only there does a library ship beside the executable.
    let is_windows = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let (emit, file) = if is_windows { ("cdylib", "bbar_core.dll") } else { ("staticlib", "libbbar_core.a") };
    let library = out.join(file);

    println!("cargo:rerun-if-changed=assets/icon.ico");
    for entry in fs::read_dir("core").expect("read core/").flatten() {
        println!("cargo:rerun-if-changed={}", entry.path().display());
    }

    let mut blood = Command::new("blood");
    blood.current_dir("core").args(["build", "bbar", "--emit", emit, "-o"]).arg(&library);
    let status = blood.status().expect("`blood` is not on PATH; run `mise install` in the repository");
    assert!(status.success(), "blood build failed");

    println!("cargo:rustc-link-search=native={}", out.display());
    if is_windows {
        println!("cargo:rustc-link-lib=dylib=bbar_core");
        copy_beside_executable(&library, &out);
        winresource::WindowsResource::new().set_icon("assets/icon.ico").set("ProductName", "bbar").set("FileDescription", "bbar").compile().expect("add the icon");
    } else {
        println!("cargo:rustc-link-lib=static=bbar_core");
    }
}

/// Windows loads DLLs from beside the exe, which is the parent of cargo's `build` directory. Tests run one folder below.
fn copy_beside_executable(library: &Path, out: &Path) {
    let build = out.ancestors().find(|p| p.ends_with("build")).expect("OUT_DIR sits inside `build`");
    let profile = build.parent().expect("`build` sits inside the profile directory");
    for folder in [profile.to_path_buf(), profile.join("deps")] {
        fs::create_dir_all(&folder).expect("create the profile's folders");
        fs::copy(library, folder.join("bbar_core.dll")).expect("copy the DLL beside the executable");
    }
}
