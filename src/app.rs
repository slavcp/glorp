use crate::utils::config;
use crate::{constants, handlers, modules, utils, window};
use anyhow::Context;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use glorp_common::{FRAME_TIMING_NAME, SharedTimingState};
use std::{
    fs,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::Foundation::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::WindowsAndMessaging::SetTimer;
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
static LAST_RENDER_STATS: Mutex<Option<(u64, u64)>> = Mutex::new(None);
static SCRIPT_ID: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

pub fn publish_render_stats(webview: &ICoreWebView2) {
    let ptr = SHARED_STATS_PTR.load(Ordering::SeqCst);
    if ptr == 0 {
        return;
    }
    let shared = unsafe { &*(ptr as *const SharedTimingState) };
    let fps = shared.fps.load(Ordering::Relaxed);
    let frame_ns = shared.frame_ns.load(Ordering::Relaxed);
    let current = (fps, frame_ns);

    let mut last = LAST_RENDER_STATS.lock().unwrap();
    if fps > 0 && *last != Some(current) {
        *last = Some(current);
        let _ = handlers::post_json(webview, &serde_json::json!({ "fpsInfo": fps }));
    }
}

pub fn replace_js_bundle(webview: &ICoreWebView2, js_content: &str) {
    let script_id = SCRIPT_ID.lock().unwrap();
    println!("updating js, {}", *script_id);

    let old_script_str = utils::create_utf_string(&*script_id);
    let new_script_str = utils::create_utf_string(js_content);

    unsafe {
        let _ = webview.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(old_script_str.as_ptr()));
        let _ = webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(new_script_str.as_ptr()), None);
    }
}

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

fn init_render_timing() -> anyhow::Result<()> {
    let webview2_folder = utils::webview2_dir()?;
    let hard_flip = config("hardFlip", true);

    if hard_flip {
        if SHARED_STATS_PTR.load(Ordering::Acquire) == 0 {
            let fps_limit = config("renderFpsLimit", 0);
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
        // prevent dll sideloading on hardFlip render hook toggle so GPU process runs stock swapchain
        fs::rename(webview2_folder.join("OLD_vk_swiftshader.dll"), webview2_folder.join("vk_swiftshader.dll")).ok();
    } else {
        fs::rename(webview2_folder.join("vk_swiftshader.dll"), webview2_folder.join("OLD_vk_swiftshader.dll")).ok();
    }
    Ok(())
}

fn build_browser_args() -> String {
    let mut args = modules::flaglist::load().unwrap_or_else(|e| {
        eprintln!("failed to load flags, using defaults: {e:#}");
        serde_json::from_str::<Vec<String>>(constants::DEFAULT_FLAGS).unwrap_or_default().join(" ")
    });
    if config("uncapFps", true) {
        args.push_str(" --disable-frame-rate-limit");
    }
    #[cfg(debug_build)]
    args.push_str(" --remote-debugging-port=9222");
    args
}

fn connect_discord_rpc() -> Arc<Mutex<Option<DiscordIpcClient>>> {
    let discord_client: Arc<Mutex<Option<DiscordIpcClient>>> = Arc::new(Mutex::new(None));
    if config("discordRPC", true) {
        let client_slot = discord_client.clone();
        std::thread::spawn(move || {
            let mut client = DiscordIpcClient::new(constants::DISCORD_CLIENT_ID);
            if client.connect().is_ok() {
                *client_slot.lock().unwrap() = Some(client);
            }
        });
    }
    discord_client
}

fn apply_process_priority_async() {
    let priority_level = config("webviewPriority", "High".to_string());
    if let Err(e) = modules::priority::set(&priority_level) {
        eprintln!("failed to set process priority: {e:#}");
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(2));
        if let Err(e) = modules::priority::set(&priority_level) {
            eprintln!("failed to apply priority to spawned webview processes: {e:#}");
        }
    });
}

fn attach_js_bundle(webview: &ICoreWebView2) -> anyhow::Result<()> {
    let js_bundle = load_js_bundle();
    if js_bundle.is_empty() {
        return Ok(());
    }
    let handler = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(move |_, id| {
        *SCRIPT_ID.lock().unwrap() = id;
        Ok(())
    }));
    unsafe {
        webview
            .AddScriptToExecuteOnDocumentCreated(PCWSTR(utils::create_utf_string(js_bundle).as_ptr()), &handler)
            .context("AddScriptToExecuteOnDocumentCreated")?;
    }
    Ok(())
}

fn register_webview_events(main_window: &window::Window, discord_client: &Arc<Mutex<Option<DiscordIpcClient>>>) -> anyhow::Result<()> {
    handlers::set_handlers(&main_window.webview, &main_window.env, main_window.hwnd).context("set_handlers")?;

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

    Ok(())
}

pub fn create_main_window(env: Option<ICoreWebView2Environment>) -> anyhow::Result<window::Window> {
    init_render_timing()?;

    let args = build_browser_args();
    let start_mode = config("startMode", "Remember Previous".to_string());
    let state = if start_mode == "Remember Previous" {
        config("lastPosition", None::<window::WindowState>)
    } else {
        None
    };

    let main_window = window::Window::new_core(&start_mode, args, env, state)?;
    let discord_client = connect_discord_rpc();

    if config("userscripts", true)
        && let Err(e) = modules::userscripts::load(&main_window.webview, false)
    {
        eprintln!("Failed to load userscripts: {e:#}");
    }

    attach_js_bundle(&main_window.webview)?;
    register_webview_events(&main_window, &discord_client)?;

    unsafe {
        main_window.webview.Navigate(w!("https://krunker.io")).context("Navigate")?;
        main_window.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC).context("MoveFocus")?;
    }

    apply_process_priority_async();

    if config("renderStats", false) {
        unsafe {
            SetTimer(Some(main_window.hwnd), 1, 100, None);
        }
    }

    Ok(main_window)
}
