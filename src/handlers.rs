use crate::{modules, utils, utils::config, window};
use anyhow::Context;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient, activity};
use glorp_common::{SharedTimingState, debug_print};
use std::{
    process,
    sync::{Arc, Mutex, atomic::Ordering},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::*, UI::Shell::SHCreateMemStream, UI::WindowsAndMessaging::*},
    core::*,
};

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum ClientMessage {
    SetConfig { setting: String, value: serde_json::Value },
    ObsPlugin { value: bool },
    GetInfo,
    Drag { value: bool },
    Throttle { status: String },
    Close,
    ClearCache,
    Open { target: String },
    RpcUpdate { mode: String, map: String },
    ToggleRboost { value: bool },
    Ping,
}

pub fn post_json<T: serde::Serialize>(webview: &ICoreWebView2, payload: &T) {
    if let Ok(json) = serde_json::to_string(payload) {
        unsafe {
            webview.PostWebMessageAsJson(PCWSTR(utils::create_utf_string(json).as_ptr())).ok();
        }
    }
}

pub fn set_permission_requested_handler(webview: &ICoreWebView2, token: &mut i64) {
    let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args: Option<ICoreWebView2PermissionRequestedEventArgs>| {
        if let Some(args) = args {
            unsafe {
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW).ok();
            }
        }
        Ok(())
    }));
    unsafe {
        webview.add_PermissionRequested(&handler, token).ok();
    }
}

pub fn set_web_resource_requested_handler(webview: &ICoreWebView2, env: &ICoreWebView2Environment, token: &mut i64) {
    let env_clone = env.clone();
    let swaps = if config("swapper", true) {
        match modules::swapper::load(webview) {
            Ok(swaps) => swaps,
            Err(e) => {
                eprintln!("failed to load swapper: {e:#}");
                std::collections::HashMap::new()
            }
        }
    } else {
        std::collections::HashMap::new()
    };

    let handler = WebResourceRequestedEventHandler::create(Box::new(move |webview, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let request: ICoreWebView2WebResourceRequest = unsafe { args.Request()? };
        let mut uri = PWSTR::null();
        unsafe { request.Uri(&mut uri)? };
        let uri = take_pwstr(uri);

        if uri.contains("krunker.io") {
            if uri.contains("game-info") || uri.contains("lobby-ranked") {
                if let Some(webview) = webview {
                    unsafe {
                        webview.PostWebMessageAsJson(w!("{\"type\":\"game-updated\"}")).ok();
                    }
                }
                return Ok(());
            }

            let filename: &str = uri.split("krunker.io/").nth(1).and_then(|s| s.split('?').next()).unwrap_or("");

            if let Some(bytes) = swaps.get(filename)
                && let Some(stream) = unsafe { SHCreateMemStream(Some(bytes.as_ref())) }
            {
                let response = unsafe { env_clone.CreateWebResourceResponse(&stream, 200, w!("OK"), w!("Access-Control-Allow-Origin: *"))? };
                unsafe { args.SetResponse(Some(&response))? };
                return Ok(());
            }
        }

        unsafe {
            request.SetUri(PCWSTR::null())?;
        }
        Ok(())
    }));

    unsafe {
        webview.add_WebResourceRequested(&handler, token).ok();
    }
}

pub fn set_new_window_requested_handler(webview: &ICoreWebView2, env: &ICoreWebView2Environment, token: &mut i64) {
    let env_clone = env.clone();
    let handler = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        let features = unsafe { args.WindowFeatures()? };
        let mut has_position: BOOL = false.into();
        let mut has_size: BOOL = false.into();
        unsafe {
            _ = features.HasPosition(&mut has_position);
            _ = features.HasSize(&mut has_size);
        };
        let mut window_state = None;
        if has_position.as_bool() && has_size.as_bool() {
            let mut left = 0;
            let mut top = 0;
            let mut width = 0;
            let mut height = 0;
            unsafe {
                _ = features.Left(&mut left);
                _ = features.Top(&mut top);
                _ = features.Width(&mut width);
                _ = features.Height(&mut height);
            };

            window_state = Some(window::WindowState {
                fullscreen: false,
                position: window::Position {
                    left: left as i32,
                    top: top as i32,
                    right: left as i32 + width as i32,
                    bottom: top as i32 + height as i32,
                },
            });
        }

        let deferral = unsafe { args.GetDeferral()? };
        unsafe {
            args.SetHandled(true)?;
        }
        let (hwnd, window_state) = match window::create_window("Custom", true, window_state) {
            Ok(res) => res,
            Err(e) => {
                eprintln!("failed to create popup window: {e:#}");
                unsafe { deferral.Complete().ok() };
                return Ok(());
            }
        };
        let mut uri = PWSTR::null();
        let _ = unsafe { args.Uri(&mut uri) };
        let uri = take_pwstr(uri);
        let args = utils::UnsafeSend::new(args);
        let deferral = utils::UnsafeSend::new(deferral);
        let env_for_creation = env_clone.clone();
        let env_for_handler = utils::UnsafeSend::new(env_clone.clone());
        window::create_core_webview2_controller_async(hwnd, env_for_creation, window_state, move |controller| {
            let res: anyhow::Result<()> = (|| {
                let controller = controller?;
                let webview = unsafe { controller.CoreWebView2()? };
                if uri.contains("krunker.io/social.html")
                    && config("userscripts", false)
                    && let Err(e) = modules::userscripts::load(&webview, true)
                {
                    eprintln!("can't load userscripts on social window: {e:#}");
                }

                unsafe {
                    args.take().SetNewWindow(&webview)?;
                }
                set_handlers(&webview, &env_for_handler);
                Ok(())
            })();

            if let Err(e) = res {
                eprintln!("failed to initialize popup webview: {e:#}");
            }
            unsafe {
                deferral.take().Complete().ok();
            }
        });

        Ok(())
    }));

    unsafe {
        webview.add_NewWindowRequested(&handler, token).ok();
    }
}

pub fn set_handlers<T: utils::EnvironmentRef>(webview: &ICoreWebView2, env_wrapper: &T) {
    let env: &ICoreWebView2Environment = env_wrapper.env_ref();
    let mut token = 0i64;

    set_permission_requested_handler(webview, &mut token);

    if config("blocklist", true) {
        modules::blocklist::load(webview);
    }

    set_web_resource_requested_handler(webview, env, &mut token);
    set_new_window_requested_handler(webview, env, &mut token);
}

pub fn send_info(webview: &ICoreWebView2) -> anyhow::Result<()> {
    let version = env!("CARGO_PKG_VERSION");
    let mut info_map = serde_json::Map::new();
    info_map.insert("settings".to_string(), serde_json::json!(&*crate::CONFIG.lock().unwrap()));
    info_map.insert("version".to_string(), serde_json::Value::String(version.to_string()));

    let launch_args = crate::LAUNCH_ARGS.lock().unwrap();
    if !launch_args.is_empty() {
        info_map.insert("launchArgs".to_string(), serde_json::Value::String(launch_args.join(" ")));
    }
    drop(launch_args);

    let info_json = serde_json::to_string_pretty(&info_map)?;
    let info_str = utils::create_utf_string(info_json);
    unsafe {
        webview.PostWebMessageAsJson(PCWSTR(info_str.as_ptr()))?;
    }
    Ok(())
}

pub fn open_documents_subpath(target: &str) -> anyhow::Result<()> {
    let settings_dir = utils::settings_dir()?;
    let path_to_open = match target {
        "blocklist" => settings_dir.join("user_blocklist.json"),
        "swapper" => settings_dir.join("swapper"),
        "userscripts" => settings_dir.join("scripts"),
        _ => return Ok(()),
    };
    process::Command::new("explorer.exe")
        .arg(path_to_open)
        .spawn()
        .context("failed to launch explorer.exe")?;
    Ok(())
}

pub fn handle_web_message(
    webview: &ICoreWebView2,
    main_window: &window::Window,
    discord_client: &Arc<Mutex<Option<DiscordIpcClient>>>,
    message_json: &str,
) -> anyhow::Result<()> {
    debug_print!("web message: {message_json}");
    let message: ClientMessage = serde_json::from_str(message_json).context("invalid client message")?;

    match message {
        ClientMessage::SetConfig { setting, value } => {
            if setting == "renderFpsLimit"
                && let Some(fps_limit) = value.as_u64()
            {
                let ptr = crate::app::SHARED_STATS_PTR.load(Ordering::SeqCst);
                if ptr != 0 {
                    unsafe {
                        (*(ptr as *const SharedTimingState)).target_fps.store(fps_limit, Ordering::Relaxed);
                    }
                }
            }

            crate::CONFIG.lock().unwrap().set(&setting, value);
        }
        ClientMessage::ObsPlugin { value } => {
            modules::obs::set_plugin_installed(webview, value);
            if !value {
                crate::CONFIG.lock().unwrap().set("obsCapturePlugin", false);
            }
        }
        ClientMessage::GetInfo => {
            send_info(webview)?;
        }
        ClientMessage::Drag { value } => {
            const ENABLED: usize = 2;
            const DISABLED: usize = 0;
            unsafe {
                PostMessageW(main_window.widget_wnd, WM_USER, WPARAM(if value { DISABLED } else { ENABLED }), LPARAM(0)).ok();
            }
        }
        ClientMessage::Throttle { status } => {
            let setting = if status == "game" { "throttle" } else { "inMenuThrottle" };
            utils::set_cpu_throttling(webview, config(setting, 1.0));
        }
        ClientMessage::Close => unsafe {
            PostQuitMessage(0);
        },
        ClientMessage::ClearCache => {
            // keep dedupe cache in sync
            utils::set_cpu_throttling(webview, 1.0);
            unsafe {
                webview.CallDevToolsProtocolMethod(w!("Network.clearBrowserCache"), w!("{}"), None).ok();
                webview
                    .CallDevToolsProtocolMethod(w!("Storage.clearDataForOrigin"), w!("{\"origin\": \"*\", \"storageTypes\": \"all\"}"), None)
                    .ok();
                webview.Reload().ok();
            }
        }
        ClientMessage::Open { target } => {
            open_documents_subpath(&target)?;
        }
        ClientMessage::RpcUpdate { mode, map } => {
            let state = format!("{mode} on {map}");
            if let Some(client) = &mut *discord_client.lock().unwrap() {
                let activity = activity::Activity::new().details("Krunker").state(&state).assets(activity::Assets::new());
                if let Err(e) = client.set_activity(activity) {
                    eprintln!("Failed to set rpc activity: {}", e);
                }
            }
        }
        ClientMessage::ToggleRboost { value } => {
            const ENABLED: usize = 1;
            const DISABLED: usize = 3;
            unsafe {
                PostMessageW(main_window.widget_wnd, WM_USER, WPARAM(if value { ENABLED } else { DISABLED }), LPARAM(0)).ok();
            }
        }
        ClientMessage::Ping => {
            modules::ping::ping(main_window.hwnd);
        }
    }

    Ok(())
}
