#![cfg_attr(feature = "packaged", windows_subsystem = "windows")]
use glorp_common::SharedTimingState;
use std::{
    env, sync,
    sync::{LazyLock, Mutex, atomic::Ordering},
};
use windows::{Win32::UI::WindowsAndMessaging::*, core::*};

mod app;
mod config;
mod constants;
mod handlers;
mod utils;
mod window;
pub mod modules {
    pub mod blocklist;
    pub mod flaglist;
    pub mod lifecycle;
    pub mod obs;
    pub mod ping;
    pub mod priority;
    pub mod swapper;
    pub mod userscripts;
}

static LAUNCH_ARGS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(env::args().skip(1).collect()));
static CONFIG: LazyLock<Mutex<config::Config>> = LazyLock::new(|| {
    Mutex::new(config::Config::load().unwrap_or_else(|e| {
        eprintln!("failed to load config, using defaults: {e:#}");
        config::Config::defaults()
    }))
});
static JS_VERSION: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new("0.0.0".to_string()));
static SCRIPT_ID: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

fn run() -> anyhow::Result<()> {
    if modules::obs::handle_cli_flags() {
        return Ok(());
    }

    modules::lifecycle::register_instance();
    #[cfg(feature = "packaged")]
    {
        if let Err(e) = modules::lifecycle::set_panic_hook() {
            eprintln!("failed to set panic hook: {e:#}");
        }
        if let Err(e) = modules::lifecycle::installer_cleanup() {
            eprintln!("failed to clean up installer files: {e:#}");
        }
    }

    if let Err(e) = app::init_fs() {
        eprintln!("failed to set all the files in place: {e:#}");
    }

    let window = app::create_main_window(None)?;
    let (_tx, rx) = sync::mpsc::channel::<String>();
    #[cfg(feature = "auto-update")]
    {
        use utils::config;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        let main_thread_id = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
        if config("checkUpdates", true) {
            std::thread::spawn(move || {
                if let Err(e) = modules::lifecycle::check_major_update() {
                    eprintln!("major update check failed: {e:#}");
                }
                match modules::lifecycle::check_minor_update() {
                    Ok(Some(new_js)) => {
                        _tx.send(new_js).ok();
                        unsafe {
                            PostThreadMessageW(main_thread_id, constants::WM_MINOR_UPDATE_READY, WPARAM(0), LPARAM(0)).ok();
                        }
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("minor update check failed: {e:#}"),
                }
            });
        }
    }
    if utils::config("renderStats", false) {
        unsafe {
            SetTimer(None, 1, 100, None);
        }
    }
    let mut last_render_stats: Option<(u64, u64)> = None;
    let mut msg: MSG = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0).into() } {
        unsafe {
            _ = TranslateMessage(&msg);
        }

        if msg.message == constants::WM_MINOR_UPDATE_READY
            && let Ok(js_content) = rx.try_recv()
        {
            let script_id = SCRIPT_ID.lock().unwrap();
            println!("updating js, {}", *script_id);

            let old_script_str = utils::create_utf_string(&*script_id);
            let new_script_str = utils::create_utf_string(js_content);

            unsafe {
                window.webview.RemoveScriptToExecuteOnDocumentCreated(PCWSTR(old_script_str.as_ptr())).ok();
                window.webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(new_script_str.as_ptr()), None).ok();
            }
        }

        if msg.message == WM_TIMER {
            let ptr = app::SHARED_STATS_PTR.load(Ordering::SeqCst);
            if ptr != 0 {
                let shared = unsafe { &*(ptr as *const SharedTimingState) };
                let fps = shared.fps.load(Ordering::Relaxed);
                let frame_ns = shared.frame_ns.load(Ordering::Relaxed);
                let current = (fps, frame_ns);

                if fps > 0 && last_render_stats != Some(current) {
                    last_render_stats = Some(current);

                    let payload = format!("{{\"fpsInfo\":{}}}", fps);
                    let payload_str = utils::create_utf_string(payload);

                    unsafe {
                        window.webview.PostWebMessageAsJson(PCWSTR(payload_str.as_ptr())).ok();
                    }
                }
            }
        }

        unsafe {
            DispatchMessageW(&msg);
        }
    }

    if let Err(e) = CONFIG.lock().unwrap().save() {
        eprintln!("failed to save config: {e:#}");
    }
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("application error: {e:#}");
    }
}
