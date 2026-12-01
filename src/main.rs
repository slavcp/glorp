#![cfg_attr(feature = "packaged", windows_subsystem = "windows")]
use std::{
    env,
    sync::{LazyLock, Mutex},
};
use windows::Win32::UI::WindowsAndMessaging::*;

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

fn run() -> anyhow::Result<()> {
    if modules::obs::handle_cli_flags()? {
        return Ok(());
    }

    modules::lifecycle::register_instance();
    modules::lifecycle::init_packaged();

    app::init_fs()?;
    std::thread::spawn(modules::obs::sync_plugin);

    let window = app::create_main_window(None)?;
    let update_rx = modules::lifecycle::start_update_checker();

    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0).into() } {
        unsafe {
            _ = TranslateMessage(&msg);
        }

        if msg.message == constants::WM_MINOR_UPDATE_READY
            && let Some(rx) = update_rx.as_ref()
            && let Ok(js_content) = rx.try_recv()
        {
            app::replace_js_bundle(&window.webview, &js_content);
        }

        if msg.message == WM_TIMER {
            app::publish_render_stats(&window.webview);
        }

        unsafe {
            DispatchMessageW(&msg);
        }
    }

    utils::save_config()?;
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("application error: {e:#}");
    }
}
