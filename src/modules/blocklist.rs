use crate::{constants, utils};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::core::*;

const EXAMPLE_BLOCKLIST: &str = r#"{
    "blocked": [
        "*://example1.com",
        "*://*.example2.com/*"
    ],
    "disabled_defaults": [
        ""
    ]
}"#;

pub fn load(webview_window: &ICoreWebView2) -> anyhow::Result<()> {
    let webview_22: ICoreWebView2_22 = webview_window.cast()?;
    for url in utils::load_filtered_list("user_blocklist.json", constants::DEFAULT_BLOCKLIST, EXAMPLE_BLOCKLIST)? {
        unsafe {
            webview_22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                PCWSTR(utils::create_utf_string(url).as_ptr()),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        }
    }
    Ok(())
}
