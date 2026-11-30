use crate::utils::config;
use crate::{constants, handlers, modules, utils, window};
use anyhow::Context;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use glorp_common::{FRAME_TIMING_NAME, SharedTimingState};
use std::{
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::*;
use windows::core::*;

pub fn init_fs() -> anyhow::Result<()> {
    let client_dir = utils::settings_dir()?;
    let swap_dir = client_dir.join("swapper");
    let scripts_dir = client_dir.join("scripts").join("social");
    let resources_dir = utils::resources_dir()?;

    fs::create_dir_all(&swap_dir)?;
    fs::create_dir_all(&scripts_dir)?;
    fs::create_dir_all(&resources_dir)?;
    Ok(())
}

pub(crate) static SHARED_STATS_PTR: AtomicU64 = AtomicU64::new(0);

fn load_js_bundle() -> String {
    #[cfg(feature = "auto-update")]
    match modules::lifecycle::read_js_bundle() {
        Ok(buffer) => return buffer,
        Err(e) => eprintln!("failed to read updated js bundle, using built-in fallback: {e:#}"),
    }

    #[cfg(feature = "editor-ignore")]
    {
        include_str!("../target/bundle.js").to_string()
    }
    #[cfg(not(feature = "editor-ignore"))]
    String::new()
}

pub fn create_main_window(env: Option<ICoreWebView2Environment>) -> anyhow::Result<window::Window> {
    let webview2_folder = utils::webview2_dir()?;

    let fps_limit = config("renderFpsLimit", 0);
    if config("hardFlip", true) {
        unsafe {
            if let Ok(mapping) = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                size_of::<SharedTimingState>() as u32,
                FRAME_TIMING_NAME,
            ) {
                let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size_of::<SharedTimingState>());
                if !view.Value.is_null() {
                    std::ptr::write_bytes(view.Value as *mut u8, 0, size_of::<SharedTimingState>());
                    let shared = &*(view.Value as *const SharedTimingState);
                    shared.target_fps.store(fps_limit, Ordering::Relaxed);
                    SHARED_STATS_PTR.store(view.Value as u64, Ordering::SeqCst);
                }
            }
        }
    }

    let mut args = modules::flaglist::load().unwrap_or_else(|e| {
        eprintln!("failed to load flags, using defaults: {e:#}");
        serde_json::from_str::<Vec<String>>(constants::DEFAULT_FLAGS).unwrap_or_default().join(" ")
    });
    if config("uncapFps", true) {
        args.push_str(" --disable-frame-rate-limit");
    }
    #[cfg(debug_build)]
    args.push_str(" --remote-debugging-port=9222");

    let start_mode = config("startMode", "Remember Previous".to_string());
    let state = if start_mode == "Remember Previous" {
        config("lastPosition", None::<window::WindowState>)
    } else {
        None
    };

    // prevent dll sideloading on hardFlip render hook toggle so GPU process runs stock swapchain
    if config("hardFlip", true) {
        fs::rename(webview2_folder.join("OLD_vk_swiftshader.dll"), webview2_folder.join("vk_swiftshader.dll")).ok();
    } else {
        fs::rename(webview2_folder.join("vk_swiftshader.dll"), webview2_folder.join("OLD_vk_swiftshader.dll")).ok();
    }

    let main_window = window::Window::new_core(&start_mode, args, env, state)?;
    let discord_client: Arc<Mutex<Option<DiscordIpcClient>>> = Arc::new(Mutex::new(None));
    if config("discordRPC", true) {
        let mut client = DiscordIpcClient::new(constants::DISCORD_CLIENT_ID);
        if client.connect().is_ok() {
            *discord_client.lock().unwrap() = Some(client);
        }
    }

    if let Err(e) = modules::priority::set(config("webviewPriority", "High".to_string())) {
        eprintln!("failed to set process priority: {e:#}");
    }

    if config("userscripts", true)
        && let Err(e) = modules::userscripts::load(&main_window.webview, false)
    {
        eprintln!("Failed to load userscripts: {e:#}");
    }

    let main_window_ = main_window.clone();
    let js_bundle = load_js_bundle();
    if !js_bundle.is_empty() {
        let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, id| {
            *crate::SCRIPT_ID.lock().unwrap() = id;
            Ok(())
        }));
        unsafe {
            main_window
                .webview
                .AddScriptToExecuteOnDocumentCreated(PCWSTR(utils::create_utf_string(js_bundle).as_ptr()), &handler)
                .context("AddScriptToExecuteOnDocumentCreated")?;
        }
    }

    handlers::set_handlers(&main_window.webview, &main_window.env).context("set_handlers")?;

    unsafe {
        main_window
            .webview
            .cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                PCWSTR(utils::create_utf_string("*://matchmaker.krunker.io/game-info*").as_ptr()),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )
            .context("AddWebResourceRequestedFilterWithRequestSourceKinds")?;
    }

    if config("realPing", false)
        && let Err(e) = modules::ping::load(&main_window.webview)
    {
        eprintln!("Failed to initialize ping listener: {e:#}");
    }

    let main_window_for_message = main_window.clone();
    let discord_client_for_message = discord_client.clone();
    let mut web_message_token = 0i64;
    let web_message_handler = WebMessageReceivedEventHandler::create(Box::new(move |webview, args| {
        let Some(webview) = webview else {
            return Ok(());
        };
        let Some(args) = args else {
            return Ok(());
        };
        let mut message = PWSTR::null();
        unsafe {
            args.WebMessageAsJson(&mut message)?;
        }
        let message_json = take_pwstr(message);
        if let Err(e) = handlers::handle_web_message(&webview, &main_window_for_message, &discord_client_for_message, &message_json) {
            eprintln!("web message handler error: {e:#}");
        }
        Ok(())
    }));
    unsafe {
        main_window
            .webview
            .add_WebMessageReceived(&web_message_handler, &mut web_message_token)
            .context("add_WebMessageReceived")?;
    }

    unsafe {
        main_window.webview.Navigate(w!("https://krunker.io")).context("Navigate")?;
    }

    let mut accelerator_token = 0i64;
    let mut main_window_for_accelerator = main_window.clone();
    let accelerator_handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };

        let mut key_event_kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
        unsafe {
            args.KeyEventKind(&mut key_event_kind)?;
        }
        if key_event_kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
            return Ok(());
        }
        let mut pressed_key: u32 = 0;
        unsafe {
            args.VirtualKey(&mut pressed_key)?;
        }

        if let Err(e) = main_window_for_accelerator.handle_accelerator_key(pressed_key as u16) {
            eprintln!("accelerator handler error: {e:#}");
        }
        Ok(())
    }));
    unsafe {
        main_window
            .controller
            .clone()
            .add_AcceleratorKeyPressed(&accelerator_handler, &mut accelerator_token)
            .context("add_AcceleratorKeyPressed")?;
    }

    Ok(main_window_)
}
