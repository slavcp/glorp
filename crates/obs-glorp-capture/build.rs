use std::{env, fs, path::PathBuf};

fn main() {
    let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "0".into());
    let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".into());
    let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".into());
    let ver_csv = format!("{major},{minor},{patch},0");
    let ver_str = format!("{major}.{minor}.{patch}.0");

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let rc_path = out_dir.join("version.rc");
    let rc = format!(
        "1 VERSIONINFO\nFILEVERSION {ver_csv}\nPRODUCTVERSION {ver_csv}\nBEGIN\n  BLOCK \"StringFileInfo\"\n  BEGIN\n    BLOCK \"040904B0\"\n    BEGIN\n      VALUE \"ProductName\", \"Glorp OBS Capture\\0\"\n      VALUE \"FileVersion\", \"{ver_str}\\0\"\n      VALUE \"ProductVersion\", \"{ver_str}\\0\"\n    END\n  END\n  BLOCK \"VarFileInfo\"\n  BEGIN\n    VALUE \"Translation\", 0x0409, 1200\n  END\nEND\n"
    );
    fs::write(&rc_path, rc).unwrap();
    embed_resource::compile(&rc_path, embed_resource::NONE).manifest_optional().ok();
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
}
