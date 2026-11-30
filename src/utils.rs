#![allow(non_snake_case)]
use crate::CONFIG;
use anyhow::Context;
pub use glorp_common::{find_child_window_by_class, wide_str as create_utf_string};
use std::{
    collections::HashSet,
    convert, env, fs,
    io::Write,
    path::{Path, PathBuf},
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::{Foundation::CloseHandle, System::Threading::*},
    core::*,
};

#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnsafeSend<T> {
    val: T,
}

unsafe impl<T> Send for UnsafeSend<T> {}
unsafe impl<T> Sync for UnsafeSend<T> {}

impl<T> UnsafeSend<T> {
    #[inline]
    pub const fn new(val: T) -> Self {
        Self { val }
    }

    #[inline]
    pub fn take(self) -> T {
        self.val
    }
}

impl<T> std::ops::Deref for UnsafeSend<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.val
    }
}

impl<T> std::ops::DerefMut for UnsafeSend<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.val
    }
}

pub trait EnvironmentRef {
    fn env_ref(&self) -> &ICoreWebView2Environment;
}

impl EnvironmentRef for ICoreWebView2Environment {
    fn env_ref(&self) -> &ICoreWebView2Environment {
        self
    }
}

impl EnvironmentRef for UnsafeSend<ICoreWebView2Environment> {
    fn env_ref(&self) -> &ICoreWebView2Environment {
        &self.val
    }
}

pub fn LOWORD(l: usize) -> usize {
    l & 0xffff
}

pub fn HIWORD(l: usize) -> usize {
    (l >> 16) & 0xffff
}

pub fn settings_dir() -> anyhow::Result<PathBuf> {
    let profile = env::var("USERPROFILE").context("USERPROFILE environment variable is not set")?;
    Ok(PathBuf::from(profile).join("Documents").join("glorp"))
}

pub fn exe_dir() -> anyhow::Result<PathBuf> {
    let exe = env::current_exe().context("failed to determine current executable path")?;
    exe.parent().map(Path::to_path_buf).context("executable path has no parent directory")
}

pub fn resources_dir() -> anyhow::Result<PathBuf> {
    Ok(exe_dir()?.join("resources"))
}

pub fn webview2_dir() -> anyhow::Result<PathBuf> {
    Ok(exe_dir()?.join("WebView2"))
}

#[derive(serde::Deserialize)]
struct UserFilteredList {
    #[serde(default, alias = "blocked", alias = "flags")]
    entries: Vec<String>,
    #[serde(default)]
    disabled_defaults: HashSet<String>,
}

pub fn load_filtered_list(file_name: &str, defaults_json: &str, example_json: &str) -> Vec<String> {
    let defaults: Vec<String> = serde_json::from_str(defaults_json).unwrap_or_default();
    let Ok(dir) = settings_dir() else {
        return defaults;
    };
    let path = dir.join(file_name);

    let Ok(mut file) = fs::OpenOptions::new().write(true).read(true).create(true).truncate(false).open(&path) else {
        eprintln!("can't open {}", path.display());
        return defaults;
    };

    if file.metadata().is_ok_and(|m| m.len() == 0) {
        file.write_all(example_json.as_bytes()).ok();
    }

    let content = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("can't read {}: {e}", path.display());
            reset_example_file(&mut file, example_json);
            return defaults;
        }
    };

    let list = match serde_json::from_str::<UserFilteredList>(&content) {
        Ok(list) => list,
        Err(e) => {
            eprintln!("can't parse {}: {e}", path.display());
            reset_example_file(&mut file, example_json);
            return defaults;
        }
    };

    defaults
        .into_iter()
        .filter(|entry| !list.disabled_defaults.contains(entry))
        .chain(list.entries)
        .collect()
}

fn reset_example_file(file: &mut fs::File, example_json: &str) {
    file.set_len(0).ok();
    file.write_all(example_json.as_bytes()).ok();
}

pub fn config<T: serde::de::DeserializeOwned>(setting: &str, default: T) -> T {
    CONFIG.lock().unwrap().get(setting).unwrap_or(default)
}

pub fn set_config<T: serde::Serialize>(setting: &str, value: T) {
    CONFIG.lock().unwrap().set(setting, value);
}

pub fn config_json() -> serde_json::Value {
    serde_json::json!(&*CONFIG.lock().unwrap())
}

pub fn save_config() -> anyhow::Result<()> {
    CONFIG.lock().unwrap().save()
}

pub fn kill(wanted_process_name: &str) {
    unsafe {
        let current_pid = GetCurrentProcessId();
        glorp_common::for_each_process(|pid, exe_slice| {
            if pid != current_pid
                && glorp_common::utf16_contains_ignore_ascii_case(exe_slice, wanted_process_name)
                && let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, pid)
            {
                TerminateProcess(process, 0).ok();
                CloseHandle(process).ok();
            }
            true
        });
    }
}

static LAST_THROTTLE_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1.0f32.to_bits());

pub fn set_cpu_throttling(webview: &ICoreWebView2, value: f32) {
    // dedupe identical rates so we don't restart the webviews throttling thread unnecessarily
    if LAST_THROTTLE_BITS.swap(value.to_bits(), std::sync::atomic::Ordering::Relaxed) == value.to_bits() {
        return;
    }
    unsafe {
        webview
            .CallDevToolsProtocolMethod(
                w!("Emulation.setCPUThrottlingRate"),
                PCWSTR(create_utf_string(format!("{{\"rate\":{}}}", value)).as_ptr()),
                None,
            )
            .ok();
    }
}

pub fn atomic_write(path: &impl AsRef<Path>, data: &impl convert::AsRef<[u8]>) -> anyhow::Result<()> {
    let path = path.as_ref();
    let tmp_path = path.with_extension("tmp");
    fs::write(&tmp_path, data).with_context(|| format!("failed to write temporary file {}", tmp_path.display()))?;
    fs::rename(&tmp_path, path).with_context(|| format!("failed to rename {} to {}", tmp_path.display(), path.display()))?;
    Ok(())
}
