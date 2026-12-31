
use std::path::{Path, PathBuf};

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // macOS (Apple Silicon + Intel): link Metal/OpenGL frameworks for
    // eframe "glow". Done here (not .cargo/config.toml) so it applies
    // automatically in CI and locally without extra setup files.
    if target_os == "macos" {
        println!("cargo:rerun-if-changed=src/mac_documents.m");
        println!("cargo:rerun-if-changed=src/mac_disc.h");
        println!("cargo:rustc-link-lib=framework=Security");
        println!("cargo:rerun-if-changed=src/mac_power.m");
        println!("cargo:rustc-link-lib=framework=IOKit");
        cc::Build::new().file("src/mac_power.m").file("src/mac_documents.m").flag("-fobjc-arc").compile("valor_documents");
        println!("cargo:rustc-link-lib=framework=ServiceManagement");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Metal");
        println!("cargo:rustc-link-lib=framework=OpenGL");
        println!("cargo:rustc-link-lib=framework=CoreFoundation");
        // Minimum deployment target: macOS 11 (first Apple Silicon release).
        // Harmless if the toolchain default is already >= 11.
        let min = std::env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "11.0".to_string());
        println!("cargo:rustc-link-arg=-mmacosx-version-min={min}");
        return;
    }

    if target_os != "windows" {
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let ico_path = manifest_dir.join("..").join("..").join("assets").join("valor.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());
    if !ico_path.is_file() {
        println!("cargo:warning=Icon file not found at {}", ico_path.display());
        return;
    }

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap_or_default());
    let rc_path = out_dir.join("valor_app.rc");
    let res_path = out_dir.join("valor_app.res");

    let ico_escaped = ico_path.to_string_lossy().replace('\\', "/");
    let version = env!("CARGO_PKG_VERSION");
    let numeric_version = format!("{},{},{},0", env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH"));
    let rc_contents = format!(
        "1 ICON \"{ico_escaped}\"\n\
1 VERSIONINFO\n\
FILEVERSION {numeric_version}\n\
PRODUCTVERSION {numeric_version}\n\
FILEFLAGSMASK 0x3fL\n\
FILEFLAGS 0x0L\n\
FILEOS 0x40004L\n\
FILETYPE 0x1L\n\
FILESUBTYPE 0x0L\n\
BEGIN\n\
    BLOCK \"StringFileInfo\"\n\
    BEGIN\n\
        BLOCK \"040904B0\"\n\
        BEGIN\n\
            VALUE \"CompanyName\", \"Valor\"\n\
            VALUE \"FileDescription\", \"Valor Media Player\"\n\
            VALUE \"FileVersion\", \"{version}\"\n\
            VALUE \"InternalName\", \"Valor\"\n\
            VALUE \"OriginalFilename\", \"Valor.exe\"\n\
            VALUE \"ProductName\", \"Valor\"\n\
            VALUE \"ProductVersion\", \"{version}\"\n\
        END\n\
    END\n\
    BLOCK \"VarFileInfo\"\n\
    BEGIN\n\
        VALUE \"Translation\", 0x0409, 1200\n\
    END\n\
END\n"
    );

    if let Err(err) = std::fs::write(&rc_path, rc_contents) {
        println!("cargo:warning=Failed to write {}: {err}", rc_path.display());
        return;
    }

    if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") && !cfg!(windows) {
        let object = out_dir.join("valor_app.o");
        let status = std::process::Command::new("x86_64-w64-mingw32-windres")
            .arg(&rc_path).args(["-O", "coff", "-o"]).arg(&object)
            .status().expect("MinGW windres is required for the Windows icon");
        assert!(status.success(), "failed to compile Windows resources");
        println!("cargo:rustc-link-arg-bins={}", object.display());
        return;
    }

    if let Some(rc_exe) = find_windows_rc() {
        let status = std::process::Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/fo")
            .arg(&res_path)
            .arg(&rc_path)
            .status();
        match status {
            Ok(s) if s.success() && res_path.is_file() => {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
            Ok(s) => {
                println!("cargo:warning=rc.exe exited with {s}; exe icon not embedded");
            }
            Err(err) => {
                println!("cargo:warning=Failed to run {}: {err}", rc_exe.display());
            }
        }
    } else {
        println!("cargo:warning=Windows SDK rc.exe not found; exe icon not embedded");
    }
}

fn find_windows_rc() -> Option<PathBuf> {
    if which_exists("rc.exe") {
        return Some(PathBuf::from("rc.exe"));
    }
    let arch_dir = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    let mut candidates = Vec::new();
    for env_key in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(base) = std::env::var_os(env_key) {
            let bin_root = PathBuf::from(base).join("Windows Kits").join("10").join("bin");
            if let Ok(entries) = std::fs::read_dir(&bin_root) {
                for entry in entries.flatten() {
                    let rc = entry.path().join(arch_dir).join("rc.exe");
                    if rc.is_file() {
                        candidates.push(rc);
                    }
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}

fn which_exists(exe: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| Path::new(&dir).join(exe).is_file())
    })
}
