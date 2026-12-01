use crate::utils;
use anyhow::Context;
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, OnceLock},
};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::*;

pub type SwapMap = Arc<HashMap<String, Arc<[u8]>>>;

static CACHED_SWAPS: OnceLock<SwapMap> = OnceLock::new();

fn recurse_swap(root_dir: &Path, swap_dir: &Path, swaps: &mut HashMap<String, Arc<[u8]>>) -> anyhow::Result<()> {
    for entry in fs::read_dir(swap_dir).with_context(|| format!("failed to read swapper dir {}", swap_dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            recurse_swap(root_dir, &path, swaps)?;
        } else if file_type.is_file() {
            let relative_path = path
                .strip_prefix(root_dir)?
                .to_str()
                .context("non-UTF-8 path in swapper directory")?
                .replace('\\', "/");

            let file_content = fs::read(&path).with_context(|| format!("failed to read {}", path.display()))?;
            swaps.insert(relative_path, Arc::from(file_content));
        }
    }
    Ok(())
}

pub fn load(window: &ICoreWebView2) -> anyhow::Result<SwapMap> {
    let swaps = if let Some(cached) = CACHED_SWAPS.get() {
        cached.clone()
    } else {
        let swap_dir = utils::settings_dir()?.join("swapper");
        fs::create_dir_all(&swap_dir)?;
        let mut loaded = HashMap::new();
        recurse_swap(&swap_dir, &swap_dir, &mut loaded)?;
        let shared = Arc::new(loaded);
        let _ = CACHED_SWAPS.set(shared.clone());
        shared
    };

    let window_22: ICoreWebView2_22 = window.cast()?;
    for relative_path in swaps.keys() {
        for pattern in [format!("*://krunker.io/{relative_path}*"), format!("*://*.krunker.io/{relative_path}*")] {
            unsafe {
                window_22
                    .AddWebResourceRequestedFilterWithRequestSourceKinds(
                        PCWSTR(utils::create_utf_string(&pattern).as_ptr()),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )
                    .with_context(|| format!("failed to add filter {pattern}"))?;
            }
        }
    }

    Ok(swaps)
}
