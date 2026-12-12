//! The exe's own icon. Windows takes a file's icon from its PE resource table, not from
//! anything the app draws, so `assets/app-icon.ico` is compiled into the binary here: the
//! Windows SDK's `rc.exe` turns a one-line script into a `.res`, and MSVC's `link.exe` accepts
//! that file as an input. Explorer, a taskbar pin and a shortcut that names no IconLocation then
//! all show the app's mark. (The running window's icon is separate: `rune::set_app_icon` decodes
//! `assets/app-icon-512.png` at startup.)
//!
//! Only the binary needs it, so the argument is scoped with `rustc-link-arg-bins`; the cdylib and
//! non-Windows targets are untouched. A toolchain without `rc.exe` (GNU, cross builds) keeps
//! building, just without the resource, and says so once.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest =
        PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));

    // Both files live in OUT_DIR and the compiler runs there, so the script names the icon
    // without a path and needs no escaping.
    let icon = std::fs::read(manifest.join("assets").join("app-icon.ico"))
        .expect("read assets/app-icon.ico");
    std::fs::write(out.join("app-icon.ico"), icon).expect("write app-icon.ico");
    // A numeric group id: Explorer, the taskbar and the shell all take resource 1 first.
    std::fs::write(out.join("music-icon.rc"), "1 ICON \"app-icon.ico\"\n")
        .expect("write music-icon.rc");

    let Some(rc) = find_rc() else {
        println!(
            "cargo:warning=rc.exe (Windows SDK) not found - rune-music.exe keeps the default blank \
             file icon; set RC to override"
        );
        return;
    };

    let status = Command::new(&rc)
        .current_dir(&out)
        .args(["/nologo", "/fo", "music-icon.res", "music-icon.rc"])
        .status();
    match status {
        Ok(status) if status.success() => {}
        Ok(status) => {
            println!(
                "cargo:warning={} music-icon.rc failed ({status}); no file icon",
                rc.display()
            );
            return;
        }
        Err(error) => {
            println!(
                "cargo:warning=could not run {} ({error}); no file icon",
                rc.display()
            );
            return;
        }
    }

    // link.exe reads .res files directly and folds their resources into the exe.
    println!(
        "cargo:rustc-link-arg-bins={}",
        out.join("music-icon.res").display()
    );
}

/// `RC` wins, then PATH, then the newest Windows 10/11 SDK that ships a host `rc.exe`
/// (`C:\Program Files (x86)\Windows Kits\10\bin\<version>\x64\rc.exe`). A machine with the MSVC
/// toolchain has one, because rustc links with the same SDK.
fn find_rc() -> Option<PathBuf> {
    if let Some(rc) = std::env::var_os("RC") {
        let rc = PathBuf::from(rc);
        if rc.is_file() {
            return Some(rc);
        }
    }

    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let kits =
        std::env::var_os("ProgramFiles(x86)").or_else(|| std::env::var_os("ProgramFiles"))?;
    let bin = PathBuf::from(kits)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(bin)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    for version in versions.iter().rev() {
        for host in ["x64", "x86", "arm64"] {
            let candidate = version.join(host).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
