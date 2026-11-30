use crate::utils;
use anyhow::Context;
use glorp_common::debug_print;
use std::{fs, io, path::PathBuf};
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows::{
    Win32::{UI::Shell::ShellExecuteW, UI::WindowsAndMessaging::SW_SHOWNORMAL},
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

pub fn set_plugin_installed(webview: &ICoreWebView2, install: bool) {
    let (ok, message) = match run_plugin_operation(install) {
        Ok(msg) => (true, msg),
        Err(e)
            if e.chain()
                .any(|cause| cause.downcast_ref::<io::Error>().is_some_and(|io| io.kind() == io::ErrorKind::PermissionDenied)) =>
        {
            let operation = if install { "--install-obs-plugin" } else { "--uninstall-obs-plugin" };
            let launched = std::env::current_exe().is_ok_and(|exe| unsafe {
                let exe = utils::create_utf_string(exe.to_string_lossy());
                let args = utils::create_utf_string(operation);
                ShellExecuteW(None, w!("runas"), PCWSTR(exe.as_ptr()), PCWSTR(args.as_ptr()), None, SW_SHOWNORMAL).0 as usize > 32
            });

            if launched {
                (true, "Windows administrator permission requested for the OBS plugin operation".to_string())
            } else {
                (false, format!("OBS plugin operation failed: {e:#}"))
            }
        }
        Err(e) => (false, format!("OBS plugin operation failed: {e:#}")),
    };

    if !ok || message.starts_with("Windows administrator") {
        crate::CONFIG.lock().unwrap().set("obsCapturePlugin", false);
    }

    debug_print!("{}", &message);

    let payload = serde_json::json!({ "type": "obs-plugin", "ok": ok, "message": message });
    if let Ok(json) = serde_json::to_string(&payload) {
        unsafe {
            webview.PostWebMessageAsJson(PCWSTR(utils::create_utf_string(json).as_ptr())).ok();
        }
    }
}

pub fn handle_cli_flags() -> bool {
    let install = std::env::args().any(|arg| arg == "--install-obs-plugin");
    let uninstall = std::env::args().any(|arg| arg == "--uninstall-obs-plugin");

    if install || uninstall {
        if let Err(_error) = run_plugin_operation(install) {
            debug_print!("elevated OBS plugin operation failed: {_error:?}");
        }
        return true;
    }

    false
}
