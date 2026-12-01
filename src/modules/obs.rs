use crate::{handlers, utils};
use anyhow::Context;
use glorp_common::debug_print;
use std::{
    ffi::c_void,
    fs, io, mem,
    path::{Path, PathBuf},
    ptr,
};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows::{
    Win32::{
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::*,
};

pub fn obs_plugin_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for variable in ["PROGRAMFILES", "PROGRAMFILES(X86)"] {
        if let Ok(root) = std::env::var(variable) {
            let directory = PathBuf::from(root).join("obs-studio").join("obs-plugins").join("64bit");
            if directory.is_dir() {
                paths.push(directory.join("obs-glorp-capture.dll"));
            }
        }
    }
    paths
}

fn dll_file_version(path: &Path) -> Option<(u32, u32)> {
    let wide = utils::create_utf_string(path.to_string_lossy());
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wide.as_ptr()), None, size, buf.as_mut_ptr() as *mut _).ok()?;
        let mut info_ptr: *mut c_void = ptr::null_mut();
        let mut info_len: u32 = 0;
        if !VerQueryValueW(buf.as_ptr() as *const _, w!("\\"), &mut info_ptr, &mut info_len).as_bool()
            || info_ptr.is_null()
            || (info_len as usize) < mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = &*(info_ptr as *const VS_FIXEDFILEINFO);
        Some((info.dwFileVersionMS, info.dwFileVersionLS))
    }
}

fn is_permission_denied(e: &anyhow::Error) -> bool {
    e.chain()
        .any(|cause| cause.downcast_ref::<io::Error>().is_some_and(|io| io.kind() == io::ErrorKind::PermissionDenied))
}

fn launch_elevated(operation: &str) -> bool {
    std::env::current_exe().is_ok_and(|exe| unsafe {
        let exe = utils::create_utf_string(exe.to_string_lossy());
        let args = utils::create_utf_string(operation);
        ShellExecuteW(None, w!("runas"), PCWSTR(exe.as_ptr()), PCWSTR(args.as_ptr()), None, SW_SHOWNORMAL).0 as usize > 32
    })
}

pub fn run_plugin_operation(install: bool) -> anyhow::Result<String> {
    let paths = obs_plugin_paths();
    let dest = paths.first().context("OBS was not found in Program Files")?;

    if install {
        let source = utils::resources_dir()?.join("obs-glorp-capture.dll");
        anyhow::ensure!(source.exists(), "bundled OBS plugin is missing");
        fs::copy(source, dest).with_context(|| format!("failed to copy plugin to {}", dest.display()))?;
        Ok(format!("OBS plugin installed to {}", dest.display()))
    } else if paths.iter().any(|p| p.exists()) {
        for path in paths.into_iter().filter(|p| p.exists()) {
            fs::remove_file(&path).with_context(|| format!("failed to remove {}", path.display()))?;
        }
        Ok("OBS plugin removed".to_string())
    } else {
        Ok("OBS plugin was not installed".to_string())
    }
}

pub fn sync_plugin() {
    if !utils::config("obsCapturePlugin", false) {
        return;
    }
    let paths = obs_plugin_paths();
    let Some(dest) = paths.first() else { return };
    let Ok(res_dir) = utils::resources_dir() else { return };
    let source = res_dir.join("obs-glorp-capture.dll");
    if !source.exists() {
        return;
    }

    let Some(bundled_ver) = dll_file_version(&source) else {
        return;
    };
    let installed_ver = if dest.exists() { dll_file_version(dest) } else { None };
    if installed_ver == Some(bundled_ver) {
        return;
    }

    let mut obs_running = false;
    glorp_common::for_each_process(|_, exe| {
        if glorp_common::utf16_eq(exe, "obs64.exe") {
            obs_running = true;
            return false;
        }
        true
    });
    if obs_running {
        debug_print!("OBS is running; skipping automatic OBS plugin update until restart");
        return;
    }

    match run_plugin_operation(true) {
        Ok(msg) => debug_print!("{msg}"),
        Err(e) if is_permission_denied(&e) => {
            launch_elevated("--install-obs-plugin");
        }
        Err(e) => eprintln!("failed to auto-update OBS plugin: {e:#}"),
    }
}

pub fn set_plugin_installed(webview: &ICoreWebView2, install: bool) -> anyhow::Result<()> {
    let (ok, message) = match run_plugin_operation(install) {
        Ok(msg) => (true, msg),
        Err(e) if is_permission_denied(&e) => {
            let operation = if install { "--install-obs-plugin" } else { "--uninstall-obs-plugin" };
            if launch_elevated(operation) {
                (true, "Windows administrator permission requested for the OBS plugin operation".to_string())
            } else {
                (false, format!("OBS plugin operation failed: {e:#}"))
            }
        }
        Err(e) => (false, format!("OBS plugin operation failed: {e:#}")),
    };

    if !ok || message.starts_with("Windows administrator") {
        utils::set_config("obsCapturePlugin", false);
    }

    debug_print!("{}", &message);

    handlers::post_json(webview, &serde_json::json!({ "type": "obs-plugin", "ok": ok, "message": message }))
}

pub fn handle_cli_flags() -> anyhow::Result<bool> {
    let install = std::env::args().any(|arg| arg == "--install-obs-plugin");
    let uninstall = std::env::args().any(|arg| arg == "--uninstall-obs-plugin");

    if install || uninstall {
        run_plugin_operation(install)?;
        return Ok(true);
    }

    Ok(false)
}
