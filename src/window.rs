use crate::{app::create_main_window, handlers, utils};
use anyhow::Context;
use std::{
    env, process, slice,
    sync::{
        self, Arc, Mutex, Once,
        atomic::{AtomicUsize, Ordering},
    },
};
use webview2_com::{Error, Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::*,
};

static WINDOW_COUNT: AtomicUsize = AtomicUsize::new(0);
static REGISTER_MAIN_CLASS: Once = Once::new();
static REGISTER_SUB_CLASS: Once = Once::new();

#[derive(Copy, Clone, serde::Serialize, serde::Deserialize, Default, Debug)]
pub struct Position {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<RECT> for Position {
    fn from(rect: RECT) -> Self {
        Position {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

#[derive(Copy, Clone, serde::Serialize, serde::Deserialize, Default, Debug)]
pub struct WindowState {
    pub fullscreen: bool,
    pub position: Position,
}

#[derive(Clone)]
pub struct Window {
    pub hwnd: HWND,
    pub env: ICoreWebView2Environment,
    pub controller: ICoreWebView2Controller,
    pub webview: ICoreWebView2,
    pub state: Arc<Mutex<WindowState>>,
    pub widget_wnd: Option<HWND>,
    pub is_subwindow: bool,
}

impl Window {
    pub fn new_core(start_mode: &str, args: String, env: Option<ICoreWebView2Environment>, state: Option<WindowState>) -> anyhow::Result<Self> {
        let (hwnd, state) = create_window(start_mode, false, state)?;
        let (controller, env, webview) = create_webview2(hwnd, args, env)?;
        let widget_wnd = Some(utils::find_child_window_by_class(hwnd, "Chrome_RenderWidgetHostHWND"));
        let window = Window {
            hwnd,
            env,
            controller,
            webview,
            state: Arc::new(Mutex::new(state)),
            widget_wnd,
            is_subwindow: false,
        };

        unsafe {
            SetWindowLongPtrW(window.hwnd, GWLP_USERDATA, Box::into_raw(Box::new(window.clone())) as isize);
        }

        Ok(window)
    }

    pub fn save_state(&self) {
        if self.is_subwindow {
            return;
        }
        unsafe {
            let styles = GetWindowLongPtrW(self.hwnd, GWL_STYLE) as u32;
            let fullscreen = (styles & WS_OVERLAPPEDWINDOW.0) == 0;
            let mut state = self.state.lock().unwrap();
            state.fullscreen = fullscreen;
            if !fullscreen && !IsIconic(self.hwnd).as_bool() {
                let mut rect = RECT::default();
                if GetWindowRect(self.hwnd, &mut rect).is_ok() {
                    state.position = Position::from(rect);
                }
            }
            utils::set_config("lastPosition", *state);
        }
    }

    pub fn toggle_fullscreen(&mut self) -> anyhow::Result<()> {
        let (currently_fullscreen, restore_pos) = {
            let state = self.state.lock().unwrap();
            (state.fullscreen, state.position)
        };

        unsafe {
            if currently_fullscreen {
                SetWindowLongPtrW(self.hwnd, GWL_STYLE, (WS_VISIBLE.0 | WS_OVERLAPPEDWINDOW.0) as _);

                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOP),
                    restore_pos.left,
                    restore_pos.top,
                    restore_pos.right - restore_pos.left,
                    restore_pos.bottom - restore_pos.top,
                    SWP_NOZORDER | SWP_FRAMECHANGED,
                )?;
                apply_titlebar_theme(self.hwnd);
            } else {
                if !IsIconic(self.hwnd).as_bool() {
                    let mut rect = RECT::default();
                    GetWindowRect(self.hwnd, &mut rect)?;
                    self.state.lock().unwrap().position = Position::from(rect);
                }

                let h_monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);

                let mut monitor_info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };

                let _ = GetMonitorInfoW(h_monitor, &mut monitor_info);

                SetWindowLongPtrW(self.hwnd, GWL_STYLE, (WS_VISIBLE.0) as _);

                SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOP),
                    monitor_info.rcMonitor.left,
                    monitor_info.rcMonitor.top,
                    monitor_info.rcMonitor.right - monitor_info.rcMonitor.left,
                    monitor_info.rcMonitor.bottom - monitor_info.rcMonitor.top,
                    SWP_NOZORDER | SWP_FRAMECHANGED,
                )?;
            }
            self.state.lock().unwrap().fullscreen = !currently_fullscreen;
        }
        Ok(())
    }

    pub fn handle_accelerator_key(&mut self, key: u16) -> anyhow::Result<()> {
        match VIRTUAL_KEY(key) {
            VK_F4 | VK_F6 => {
                utils::set_cpu_throttling(&self.webview, 1.0)?;
                unsafe {
                    let mut raw_uri = PWSTR::null();
                    self.webview.Source(&mut raw_uri)?;

                    let current_url = take_pwstr(raw_uri);

                    let target_url = current_url
                        .split_once("game=")
                        .map(|(_before, after)| after.trim())
                        .filter(|id| !id.is_empty())
                        .map(|id| format!("https://krunker.io/?exclude={}", id))
                        .unwrap_or_else(|| "https://krunker.io/".to_string());

                    let navigate_uri = HSTRING::from(&target_url);
                    self.webview.Navigate(&navigate_uri)?;

                    // wparam = 0 (unlocked)
                    PostMessageW(self.widget_wnd, WM_USER, WPARAM(0), LPARAM(0))?;
                }
            }
            VK_F5 => {
                utils::set_cpu_throttling(&self.webview, 1.0)?;
                unsafe {
                    self.webview.Reload()?;
                    // wparam = 0 (unlocked)
                    PostMessageW(self.widget_wnd, WM_USER, WPARAM(0), LPARAM(0))?;
                }
            }
            VK_F11 => self.toggle_fullscreen()?,
            VK_F12 => unsafe { self.webview.OpenDevToolsWindow()? },
            _ => {}
        }
        Ok(())
    }
}

fn windows_uses_dark_mode() -> bool {
    let mut value = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    err == ERROR_SUCCESS && value == 0
}

fn apply_titlebar_theme(hwnd: HWND) {
    let dark = BOOL::from(windows_uses_dark_mode());
    unsafe {
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        )
        .is_err()
        {
            // Windows 10 1809-1909 fallback attribute
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(19),
                &dark as *const BOOL as *const _,
                std::mem::size_of::<BOOL>() as u32,
            );
        }
    }
}

fn default_windowed_position() -> Position {
    let screen_width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let screen_height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let window_width = (screen_width as f32 * 0.8) as i32;
    let window_height = (screen_height as f32 * 0.8) as i32;
    let left = (screen_width - window_width) / 2;
    let top = (screen_height - window_height) / 2;
    Position {
        left,
        top,
        right: left + window_width,
        bottom: top + window_height,
    }
}

pub fn create_window(start_mode: &str, is_subwindow: bool, init_state: Option<WindowState>) -> anyhow::Result<(HWND, WindowState)> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = if is_subwindow {
            w!("krunker_webview_subwindow")
        } else {
            w!("krunker_webview")
        };
        let register_once = if is_subwindow { &REGISTER_SUB_CLASS } else { &REGISTER_MAIN_CLASS };
        register_once.call_once(|| {
            let icon = LoadIconW(Some(hinstance), w!("icon"))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default();
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: icon,
                hCursor: Default::default(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszMenuName: PCWSTR::null(),
                lpszClassName: class_name,
            };
            RegisterClassW(&wc);
        });

        let screen_width = GetSystemMetrics(SM_CXSCREEN);
        let screen_height = GetSystemMetrics(SM_CYSCREEN);

        let mut state: WindowState = match start_mode {
            "Borderless Fullscreen" => WindowState {
                fullscreen: true,
                position: default_windowed_position(),
            },
            "Maximized" => WindowState {
                fullscreen: false,
                position: Position {
                    left: 0,
                    top: 0,
                    right: screen_width,
                    bottom: screen_height,
                },
            },
            "Remember Previous" => init_state.unwrap_or_else(|| WindowState {
                fullscreen: true,
                position: default_windowed_position(),
            }),
            "Custom" => init_state.unwrap_or_else(|| WindowState {
                fullscreen: false,
                position: default_windowed_position(),
            }),
            _ => WindowState {
                fullscreen: false,
                position: default_windowed_position(),
            },
        };

        let rect = RECT {
            left: state.position.left,
            top: state.position.top,
            right: state.position.right,
            bottom: state.position.bottom,
        };

        // check if its on another monitor or off-screen
        let valid_size = rect.right > rect.left && rect.bottom > rect.top;
        let h_monitor = if valid_size {
            MonitorFromRect(&rect, MONITOR_DEFAULTTONULL)
        } else {
            HMONITOR::default()
        };

        let (x, y, width, height) = if h_monitor.is_invalid() {
            state.fullscreen = false;
            state.position = default_windowed_position();
            (CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT)
        } else {
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let _ = GetMonitorInfoW(h_monitor, &mut monitor);

            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;

            let clamped_x = rect.left.clamp(monitor.rcWork.left, monitor.rcWork.left.max(monitor.rcWork.right - w));
            let clamped_y = rect.top.clamp(monitor.rcWork.top, monitor.rcWork.top.max(monitor.rcWork.bottom - h));

            state.position = Position {
                left: clamped_x,
                top: clamped_y,
                right: clamped_x + w,
                bottom: clamped_y + h,
            };

            if state.fullscreen {
                (
                    monitor.rcMonitor.left,
                    monitor.rcMonitor.top,
                    monitor.rcMonitor.right - monitor.rcMonitor.left,
                    monitor.rcMonitor.bottom - monitor.rcMonitor.top,
                )
            } else {
                (clamped_x, clamped_y, w, h)
            }
        };

        let hwnd: HWND = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("glorp"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(hinstance),
            None,
        )?;

        apply_titlebar_theme(hwnd);

        if state.fullscreen {
            SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_VISIBLE.0) as _);
            SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED)?;
        }

        Ok((hwnd, state))
    }
}

pub fn create_core_webview2_controller_async<F>(hwnd: HWND, env: ICoreWebView2Environment, state: WindowState, callback: F)
where
    F: FnOnce(anyhow::Result<ICoreWebView2Controller>) + Send + 'static,
{
    let env_ = env.clone();
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |error, controller| {
        let res = match error {
            Err(err) => Err(err.into()),
            Ok(()) => match controller {
                Some(controller) => unsafe {
                    let webview = controller.CoreWebView2()?;
                    let mut rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rect);
                    let _ = controller.SetBounds(rect);
                    let window = Box::new(Window {
                        hwnd,
                        env: env_,
                        controller: controller.clone(),
                        webview,
                        state: Arc::new(Mutex::new(state)),
                        widget_wnd: None,
                        is_subwindow: true,
                    });
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(window) as isize);
                    Ok(controller)
                },
                None => Err(anyhow::anyhow!("missing webview2 controller")),
            },
        };
        callback(res);
        Ok(())
    }));

    unsafe {
        if let Err(err) = env.CreateCoreWebView2Controller(hwnd, &handler) {
            eprintln!("can't create CoreWebView2Controller: {}", err);
        }
    }
}

pub fn create_webview2(
    hwnd: HWND,
    args: String,
    provided_env: Option<ICoreWebView2Environment>,
) -> anyhow::Result<(ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2)> {
    unsafe {
        let options: CoreWebView2EnvironmentOptions = CoreWebView2EnvironmentOptions::default();
        options.set_exclusive_user_data_folder_access(false);
        options.set_are_browser_extensions_enabled(false);
        options.set_additional_browser_arguments(args);
        options.set_language("en-US".to_string());
        options.set_enable_tracking_prevention(false);
        let env = if let Some(provided_env) = provided_env {
            provided_env
        } else {
            let (etx, erx) = sync::mpsc::channel();
            let webview2_dir = utils::webview2_dir()?;
            let settings_dir = utils::settings_dir()?;
            CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                Box::new(move |environment_created_handler| {
                    CreateCoreWebView2EnvironmentWithOptions(
                        PCWSTR(utils::create_utf_string(webview2_dir.to_string_lossy()).as_ptr()),
                        PCWSTR(utils::create_utf_string(settings_dir.to_string_lossy()).as_ptr()),
                        &ICoreWebView2EnvironmentOptions::from(options),
                        &environment_created_handler,
                    )
                    .map_err(Error::WindowsError)
                }),
                Box::new(move |error_code, env| {
                    error_code?;
                    let env = env.ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                    let _ = etx.send(env);
                    Ok(())
                }),
            )
            .context("cannot create webview2 environment")?;

            erx.recv().context("webview2 environment channel closed")?
        };

        let env_ = env.clone();
        let controller = {
            let (tx, rx) = sync::mpsc::channel();

            CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| env.CreateCoreWebView2Controller(hwnd, &handler).map_err(Error::WindowsError)),
                Box::new(move |error, controller| {
                    error?;
                    let controller = controller.ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                    let mut rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rect);
                    let _ = controller.SetBounds(rect);

                    let _ = tx.send(controller);
                    Ok(())
                }),
            )
            .unwrap_or_else(|e| {
                eprintln!("crash {}", e);
                utils::kill("msedgewebview2.exe");
                let arg_present = env::args().any(|arg| arg == "crash");

                if !arg_present && let Ok(current_exe) = env::current_exe() {
                    let _ = process::Command::new(current_exe).arg("crash").spawn();
                }

                process::exit(0);
            });
            rx.recv().context("webview2 controller channel closed")?
        };
        let webview2 = controller.CoreWebView2()?;

        set_wv_settings(&webview2, &controller)?;

        Ok((controller, env_, webview2))
    }
}

pub fn set_wv_settings(webview: &ICoreWebView2, controller: &ICoreWebView2Controller) -> anyhow::Result<()> {
    unsafe {
        let controller = controller.cast::<ICoreWebView2Controller4>()?;

        controller.SetAllowExternalDrop(false)?;
        controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 0, G: 0, B: 0 })?;
        let webview2_settings = webview.Settings()?.cast::<ICoreWebView2Settings9>()?;

        webview2_settings.SetIsReputationCheckingRequired(false)?;
        webview2_settings.SetIsSwipeNavigationEnabled(false)?;
        webview2_settings.SetIsPinchZoomEnabled(false)?;
        webview2_settings.SetIsPasswordAutosaveEnabled(false)?;
        webview2_settings.SetIsGeneralAutofillEnabled(false)?;
        webview2_settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
        webview2_settings.SetAreDefaultContextMenusEnabled(false)?;
        webview2_settings.SetIsZoomControlEnabled(false)?;

        let mut raw_ua = PWSTR::null();
        webview2_settings.UserAgent(&mut raw_ua)?;
        let default_ua = take_pwstr(raw_ua);
        if !default_ua.contains("Electron") {
            let ua = HSTRING::from(format!("{default_ua} Electron"));
            webview2_settings.SetUserAgent(&ua)?;
        }
    }
    Ok(())
}

unsafe fn send_copydata_args(webview: &ICoreWebView2, lparam: LPARAM) -> anyhow::Result<()> {
    unsafe {
        let cds = &*(lparam.0 as *const COPYDATASTRUCT);
        let data = slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
        let args = std::str::from_utf8(data)?;
        handlers::post_json(webview, &serde_json::json!({ "args": args }))
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            WINDOW_COUNT.fetch_add(1, Ordering::SeqCst);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        let window_data_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Window;
        if window_data_ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let window = &mut *window_data_ptr;

        match msg {
            WM_SETFOCUS => {
                if let Ok(child) = GetWindow(hwnd, GW_CHILD) {
                    let _ = SetFocus(Some(child));
                }
            }
            WM_SETTINGCHANGE => apply_titlebar_theme(hwnd),
            WM_SIZE => {
                let bounds = RECT {
                    left: 0,
                    top: 0,
                    right: utils::loword(lparam.0 as usize) as i32,
                    bottom: utils::hiword(lparam.0 as usize) as i32,
                };
                let _ = window.controller.SetBounds(bounds);
            }
            WM_MOUSEWHEEL if !window.is_subwindow => {
                let delta = (utils::hiword(wparam.0) as i16) as i32;
                if delta != 0 {
                    let scroll_amount = delta as f32 / WHEEL_DELTA as f32;
                    let _ = handlers::post_json(&window.webview, &serde_json::json!({ "mouseWheel": scroll_amount }));
                }
            }
            WM_TIMER if wparam.0 == 1 && !window.is_subwindow => {
                crate::app::publish_render_stats(&window.webview);
            }
            crate::constants::WM_PING_RESULT if !window.is_subwindow => {
                let _ = handlers::post_json(&window.webview, &serde_json::json!({ "pingInfo": wparam.0 }));
            }
            crate::constants::WM_DOWNLOAD_PROMPT => {
                handlers::handle_download_prompt(hwnd, wparam.0);
            }
            WM_COPYDATA => {
                if !window.is_subwindow {
                    if let Err(e) = send_copydata_args(&window.webview, lparam) {
                        eprintln!("failed to forward launch args: {e:#}");
                    }
                } else if WINDOW_COUNT.load(Ordering::SeqCst) == 1 {
                    match create_main_window(Some(window.env.clone())) {
                        Ok(new_window) => {
                            if let Err(e) = send_copydata_args(&new_window.webview, lparam) {
                                eprintln!("failed to forward launch args: {e:#}");
                            }
                        }
                        Err(e) => eprintln!("failed to recreate main window: {e:#}"),
                    }
                }
            }
            WM_DESTROY => {
                if !window.is_subwindow {
                    let _ = KillTimer(Some(hwnd), 1);
                }
                let _ = window.controller.Close();
                window.save_state();

                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(window_data_ptr));
                if WINDOW_COUNT.fetch_sub(1, Ordering::SeqCst) == 1 {
                    PostQuitMessage(0);
                }
            }
            _ => (),
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}
