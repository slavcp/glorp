use glorp_common::{debug_print, find_child_window_by_class};
use std::{
    ffi::c_void,
    mem::{self, transmute},
    ptr,
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering},
        mpsc::{Sender, channel},
    },
    thread,
};
use windows::Win32::{
    Foundation::*,
    Graphics::Dwm::*,
    System::{LibraryLoader::*, SystemServices::*, Threading::*},
    UI::{
        Accessibility::*,
        Input::{KeyboardAndMouse::*, *},
        WindowsAndMessaging::*,
    },
};
use windows::core::*;

static SPACE_DOWN: INPUT = INPUT {
    r#type: INPUT_KEYBOARD,
    Anonymous: INPUT_0 {
        ki: KEYBDINPUT {
            wVk: VK_SPACE,
            wScan: 0,
            dwFlags: KEYBD_EVENT_FLAGS(0),
            time: 0,
            dwExtraInfo: 0,
        },
    },
};

static SPACE_UP: INPUT = INPUT {
    r#type: INPUT_KEYBOARD,
    Anonymous: INPUT_0 {
        ki: KEYBDINPUT {
            wVk: VK_SPACE,
            wScan: 0,
            dwFlags: KEYEVENTF_KEYUP,
            time: 0,
            dwExtraInfo: 0,
        },
    },
};

static SCROLL_SENDER: LazyLock<Sender<()>> = LazyLock::new(|| {
    let (tx, rx) = channel();
    thread::spawn(move || {
        debug_print!("webview: rampboost input thread started id={}", unsafe { GetCurrentThreadId() });
        while rx.recv().is_ok() {
            unsafe {
                let down = SendInput(&[SPACE_DOWN], mem::size_of::<INPUT>() as i32);
                Sleep(5);
                let up = SendInput(&[SPACE_UP], mem::size_of::<INPUT>() as i32);
                if down != 1 || up != 1 {
                    debug_print!("webview: rampboost SendInput incomplete down={down} up={up}");
                }
            }
        }
        debug_print!("webview: rampboost input thread ended");
    });
    tx
});

static PREV_WNDPROC_1: AtomicUsize = AtomicUsize::new(0);
static PREV_WNDPROC_2: AtomicUsize = AtomicUsize::new(0);

static DRAG_STATUS: AtomicBool = AtomicBool::new(false);
static RAMPBOOST_ENABLED: AtomicBool = AtomicBool::new(false);
static F20_DOWN: AtomicBool = AtomicBool::new(false);
static DETACHING: AtomicBool = AtomicBool::new(false);
static WINDOW_HANDLE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static HOOK_HANDLE: AtomicUsize = AtomicUsize::new(0);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);

#[inline]
unsafe fn call_prev_wndproc(prev: &AtomicUsize, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let raw = prev.load(Ordering::Acquire);
    unsafe {
        let proc_fn = transmute::<usize, WNDPROC>(raw);
        CallWindowProcW(proc_fn, hwnd, msg, wparam, lparam)
    }
}

struct ChromeWindows {
    chrome_window: HWND,
    chrome_renderwidget: HWND,
}

unsafe extern "system" fn dummy_wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn spawn_injected_audio_window() {
    let Ok(module) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let hinstance: HINSTANCE = module.into();

    let class_name = w!("Audio_Target_Class");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(dummy_wnd_proc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };
    unsafe { RegisterClassW(&wc) };

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            class_name,
            w!("glorp audio window"),
            WS_POPUP | WS_VISIBLE,
            -32000,
            -32000,
            1,
            1,
            None,
            None,
            Some(hinstance),
            None,
        )
    }) else {
        debug_print!("webview: failed to create audio window");
        return;
    };

    unsafe {
        // makes window transparent
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);

        // cloak window before pumping messages so it stays hidden from DWM captures
        let cloak_value: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &cloak_value as *const i32 as *const _, mem::size_of::<i32>() as u32);

        // set an invisible owner window so it stays off the taskbar
        let desktop_hwnd = GetDesktopWindow();
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, desktop_hwnd.0 as isize);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, Some(hwnd), 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

impl ChromeWindows {
    fn get(parent: HWND) -> Self {
        let windows = ChromeWindows {
            chrome_window: find_child_window_by_class(parent, "Chrome_WidgetWin_1"),
            chrome_renderwidget: find_child_window_by_class(parent, "Chrome_RenderWidgetHostHWND"),
        };
        debug_print!(
            "webview: child windows parent={:?} chrome={:?} render_widget={:?}",
            parent,
            windows.chrome_window,
            windows.chrome_renderwidget,
        );
        windows
    }

    unsafe fn set_window_procs(&self) {
        unsafe {
            if self.chrome_window.0.is_null() || self.chrome_renderwidget.0.is_null() {
                debug_print!("webview: cannot install window procedures because a Chrome child window is missing");
                return;
            }
            // set proc for chrome_window (store previous pointer before swapping GWLP_WNDPROC)
            let original_proc_1 = GetWindowLongPtrW(self.chrome_window, GWLP_WNDPROC);
            if original_proc_1 != wnd_proc_1 as *const () as isize {
                debug_print!("webview: original chrome wndproc={original_proc_1:#x}");
                PREV_WNDPROC_1.store(original_proc_1 as usize, Ordering::Release);
                let _previous = SetWindowLongPtrW(self.chrome_window, GWLP_WNDPROC, wnd_proc_1 as *const () as isize);
                debug_print!("webview: installed chrome wndproc, previous={_previous:#x}");
            }

            // set proc for chrome_renderwidget
            let original_proc_2 = GetWindowLongPtrW(self.chrome_renderwidget, GWLP_WNDPROC);
            if original_proc_2 != wnd_proc_widget as *const () as isize {
                debug_print!("webview: original render widget wndproc={original_proc_2:#x}");
                PREV_WNDPROC_2.store(original_proc_2 as usize, Ordering::Release);
                let _previous = SetWindowLongPtrW(self.chrome_renderwidget, GWLP_WNDPROC, wnd_proc_widget as *const () as isize);
                debug_print!("webview: installed render widget wndproc, previous={_previous:#x}");
            }
        }
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllMain(_: HINSTANCE, call_reason: u32, lpv_reserved: *mut c_void) -> BOOL {
    match call_reason {
        DLL_PROCESS_ATTACH => {
            debug_print!("webview: DLL_PROCESS_ATTACH");
            unsafe {
                let mut module = HMODULE::default();
                if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, PCWSTR(DllMain as *const () as *const u16), &mut module).is_ok() {
                    let module_raw = module.0 as usize;
                    thread::spawn(move || attach(HMODULE(module_raw as *mut c_void)));
                }
            }
        }
        DLL_PROCESS_DETACH if lpv_reserved.is_null() => {
            debug_print!("webview: DLL_PROCESS_DETACH");
            detach();
        }
        _ => (),
    }
    BOOL(1)
}

fn detach() {
    if DETACHING.swap(true, Ordering::AcqRel) {
        return;
    }
    debug_print!("webview: detaching hooks and message thread");
    unsafe {
        let hook_raw = HOOK_HANDLE.swap(0, Ordering::Relaxed);
        if hook_raw != 0 {
            let _result = UnhookWinEvent(HWINEVENTHOOK(hook_raw as _));
            debug_print!("webview: UnhookWinEvent result={_result:?}");
        }

        // terminate the message loop otherwise launching just crashes if webview2 is still running
        let thread_id = THREAD_ID.swap(0, Ordering::Relaxed);
        if thread_id != 0 {
            let _result = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            debug_print!("webview: posted message-thread shutdown result={_result:?}");
        }
    }
}

fn attach(module: HMODULE) {
    debug_print!("webview: attach started");
    unsafe {
        let parent = match FindWindowW(w!("krunker_webview"), PCWSTR::null()) {
            Ok(parent) => parent,
            Err(_error) => {
                debug_print!("webview: main window not found: {_error}, unloading");
                FreeLibraryAndExitThread(module, 0);
            }
        };
        debug_print!("webview: found main window={parent:?}");
        WINDOW_HANDLE.store(parent.0, Ordering::Relaxed);
        let chrome_windows = ChromeWindows::get(parent);
        chrome_windows.set_window_procs();

        // thread to check if the parent window has disappeared
        thread::spawn(move || {
            debug_print!("webview: parent-window monitor thread started");
            while !DETACHING.load(Ordering::Acquire) {
                let current_parent = HWND(WINDOW_HANDLE.load(Ordering::Relaxed));

                if !IsWindow(Some(current_parent)).as_bool() {
                    let new_parent = FindWindowW(w!("krunker_webview"), PCWSTR::null());

                    if let Ok(new_parent) = new_parent {
                        WINDOW_HANDLE.store(new_parent.0, Ordering::Relaxed);
                        debug_print!("webview: main window recreated={new_parent:?}");

                        let new_chrome_windows = ChromeWindows::get(new_parent);
                        new_chrome_windows.set_window_procs();
                    }
                }

                Sleep(5000);
            }
            debug_print!("webview: parent-window monitor thread exiting");
        });

        thread::spawn(spawn_injected_audio_window);

        thread::spawn(move || {
            THREAD_ID.store(GetCurrentThreadId(), Ordering::Relaxed);
            debug_print!("webview: WinEvent message thread started id={}", GetCurrentThreadId());
            let mut msg = MSG::default();
            // check whenever a window is created if it is a click-through Chrome.WindowTranslucent overlay (the pointer-lock warning bubble) and close it without closing interactive popups like <select> dropdowns
            let hook = SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_CREATE,
                None,
                Some(window_event_proc),
                GetCurrentProcessId(),
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            HOOK_HANDLE.store(hook.0 as usize, Ordering::Relaxed);
            debug_print!("webview: SetWinEventHook handle={hook:?}");

            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            debug_print!("webview: message loop ended");
        });
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn wnd_proc_1(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if DRAG_STATUS.load(Ordering::Relaxed) {
                    F20_DOWN.store(true, Ordering::Relaxed);
                    return call_prev_wndproc(&PREV_WNDPROC_1, window, WM_KEYDOWN, WPARAM(VK_F20.0 as usize), lparam);
                }
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam)
            }
            WM_LBUTTONUP => {
                if F20_DOWN.swap(false, Ordering::Relaxed) {
                    call_prev_wndproc(&PREV_WNDPROC_1, window, WM_KEYUP, WPARAM(VK_F20.0 as usize), lparam);
                }
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam)
            }
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_XBUTTONDOWN | WM_XBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => {
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, WPARAM(wparam.0 & !MK_LBUTTON.0 as usize), lparam)
            }
            WM_CHAR => LRESULT(1),
            WM_QUIT => {
                debug_print!("webview: chrome wndproc received WM_QUIT");
                detach();
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam)
            }
            // when you press esc chromium puts a few seconds of delay before the pointer can get locked again as a security measure
            WM_KEYDOWN | WM_KEYUP => {
                if wparam.0 == VK_ESCAPE.0 as usize && DRAG_STATUS.load(Ordering::Relaxed) {
                    // glorp.exe (not the webview)
                    let glorp = WINDOW_HANDLE.load(Ordering::Relaxed);
                    let _result = SetFocus(Some(HWND(glorp)));
                    debug_print!("webview: redirected Escape focus to client result={_result:?}");
                }
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam)
            }
            WM_MOUSEMOVE => {
                if DRAG_STATUS.load(Ordering::Relaxed) {
                    return call_prev_wndproc(&PREV_WNDPROC_1, window, message, WPARAM(wparam.0 & !MK_LBUTTON.0 as usize), lparam);
                }
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam)
            }
            WM_INPUT => {
                let mut buffer = mem::MaybeUninit::<RAWINPUT>::uninit();
                let mut size = mem::size_of::<RAWINPUT>() as u32;
                /*
                2 syscalls to GetRawInputData per call is NOT what we want
                we don't care about anything else other than denying any events that have a MB press, raw input behaviour itself is handled wv2
                */
                if GetRawInputData(
                    HRAWINPUT(lparam.0 as _),
                    RID_INPUT,
                    Some(buffer.as_mut_ptr() as _),
                    &mut size,
                    mem::size_of::<RAWINPUTHEADER>() as u32,
                ) != u32::MAX
                {
                    let raw = buffer.assume_init_ref();

                    if raw.data.mouse.Anonymous.Anonymous.usButtonFlags != 0 {
                        return LRESULT(1);
                    }
                }
                call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam)
            }
            _ => call_prev_wndproc(&PREV_WNDPROC_1, window, message, wparam, lparam),
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "system" fn wnd_proc_widget(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_USER => {
                // 1 = enable rampboost, 3 = disable rampboost, 2/0 = allow-drag status
                match wparam.0 {
                    1 => {
                        debug_print!("webview: enabling rampboost scroll");
                        RAMPBOOST_ENABLED.store(true, Ordering::Relaxed);
                    }
                    3 => {
                        debug_print!("webview: disabling rampboost scroll");
                        RAMPBOOST_ENABLED.store(false, Ordering::Relaxed);
                    }
                    other => {
                        let enabled = other == 2;
                        DRAG_STATUS.store(enabled, Ordering::Relaxed);
                        debug_print!("webview: drag status={enabled}");
                    }
                }
                LRESULT(1)
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_POINTERWHEEL | WM_POINTERHWHEEL => {
                if DRAG_STATUS.load(Ordering::Relaxed) {
                    if RAMPBOOST_ENABLED.load(Ordering::Relaxed) {
                        SCROLL_SENDER.send(()).ok();
                    } else {
                        let glorp = WINDOW_HANDLE.load(Ordering::Relaxed);
                        // send the message to the glorp window, from where it gets sent as a js event
                        // best fix i could find for the fps dropping when scrolling whilst still keeping scroll behaviour intact
                        PostMessageW(Some(HWND(glorp)), message, wparam, lparam).ok();
                    }
                    return LRESULT(1);
                }
                call_prev_wndproc(&PREV_WNDPROC_2, window, message, wparam, lparam)
            }
            _ => call_prev_wndproc(&PREV_WNDPROC_2, window, message, wparam, lparam),
        }
    }
}

unsafe extern "system" fn window_event_proc(_hook: HWINEVENTHOOK, _event: u32, hwnd: HWND, id_object: i32, id_child: i32, _thread: u32, _time: u32) {
    unsafe {
        if id_object != OBJID_WINDOW.0 || id_child != 0 {
            return;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TRANSPARENT.0) != 0 && !GetPropW(hwnd, w!("Chrome.WindowTranslucent")).is_invalid() {
            debug_print!("webview: closing translucent Chrome overlay window={hwnd:?} ex_style={ex_style:#x}");
            PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).ok();
        }
    }
}
