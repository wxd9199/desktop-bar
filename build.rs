use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=desktop-bar.rc");
    println!("cargo:rerun-if-changed=assets/desktop-bar.ico");
    let out_dir = env::var("OUT_DIR").unwrap();
    let obj = format!("{out_dir}/desktop-bar-res.o");
    let local_windres = env::var_os("LOCALAPPDATA")
        .map(|dir| Path::new(&dir).join(r"Temp\mingw-msvcrt\mingw64\bin\windres.exe"))
        .filter(|path| path.exists());
    let windres = local_windres
        .into_iter()
        .chain([
            Path::new(r"C:\msys64\mingw64\bin\windres.exe").to_path_buf(),
            Path::new(r"C:\msys64\ucrt64\bin\windres.exe").to_path_buf(),
        ])
        .find(|path| path.exists())
        .unwrap_or_else(|| Path::new("windres").to_path_buf());
    let status = Command::new(windres)
        .args(["desktop-bar.rc", "-O", "coff", "-o", &obj])
        .status()
        .expect("windres");
    assert!(status.success(), "windres failed");
    println!("cargo:rustc-link-arg={obj}");
}
