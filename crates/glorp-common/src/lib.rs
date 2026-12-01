use std::{
    mem,
    sync::atomic::{AtomicU32, AtomicU64},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        UI::WindowsAndMessaging::{EnumChildWindows, GetClassNameW},
    },
    core::{BOOL, PCWSTR, w},
};

pub const FRAME_TIMING_NAME: PCWSTR = w!("GlorpFrameTiming");
pub const CAPTURE_MAGIC: u32 = 0x5052_4347; // "GCRP"
pub const CAPTURE_VERSION: u32 = 2;
pub const READER_ACTIVE: u32 = 0x1;
pub const CAPTURE_INFO_SIZE: usize = 64;

#[repr(C)]
pub struct SharedTimingState {
    pub frame_ns: AtomicU64,
    pub fps: AtomicU64,
    pub target_fps: AtomicU64,
    pub capture_pid: AtomicU32,
}

#[repr(C)]
pub struct GlorpCaptureInfo {
    pub magic: AtomicU32,
    pub version: AtomicU32,
    pub dims: AtomicU64,
    pub format: AtomicU32,
    pub flags: AtomicU32,
    pub frame_counter: AtomicU64,
    pub tex_gen: AtomicU64,
    pub reserved: AtomicU64,
}

#[inline]
pub fn pack_dims(w: u32, h: u32) -> u64 {
    (w as u64) | ((h as u64) << 32)
}

#[inline]
pub fn unpack_dims(packed: u64) -> (u32, u32) {
    (packed as u32, (packed >> 32) as u32)
}

#[macro_export]
macro_rules! debug_print {
    ($($arg:tt)*) => {
        if cfg!(feature = "verbose-logs") {
            let msg = format!($($arg)*);
            let wide: Vec<u16> = msg.encode_utf16().chain(Some(0)).collect();
            #[allow(unused_unsafe)]
            unsafe {
                ::windows::Win32::System::Diagnostics::Debug::OutputDebugStringW(
                    ::windows::core::PCWSTR(wide.as_ptr()),
                );
            }
        }
    };
}

pub fn wide_str(s: impl AsRef<str>) -> Vec<u16> {
    let s = s.as_ref();
    let mut v = Vec::with_capacity(s.len() + 1);
    v.extend(s.encode_utf16());
    v.push(0);
    v
}

pub fn find_child_window_by_class(parent: HWND, class_name: &str) -> HWND {
    let target: Vec<u16> = class_name.encode_utf16().collect();
    if target.is_empty() {
        return HWND::default();
    }
    let mut data = (HWND::default(), target.as_slice());

    extern "system" fn enum_child_proc(handle: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let data = &mut *(lparam.0 as *mut (HWND, &[u16]));
            let target = data.1;
            let mut class_buf = [0u16; 256];
            let len = GetClassNameW(handle, &mut class_buf) as usize;
            if len >= target.len() && class_buf[..len].windows(target.len()).any(|w| w == target) {
                data.0 = handle;
                return BOOL(0);
            }
            BOOL(1)
        }
    }

    unsafe {
        let _ = EnumChildWindows(Some(parent), Some(enum_child_proc), LPARAM(&mut data as *mut _ as isize));
    }
    data.0
}

pub fn utf16_contains_ignore_ascii_case(haystack: &[u16], needle: &str) -> bool {
    let target: Vec<u16> = needle.encode_utf16().collect();
    if target.is_empty() || haystack.len() < target.len() {
        return false;
    }
    haystack.windows(target.len()).any(|window| {
        window
            .iter()
            .zip(target.iter())
            .all(|(&a, &b)| (a <= 0x7f && b <= 0x7f && (a as u8).eq_ignore_ascii_case(&(b as u8))) || a == b)
    })
}

pub fn utf16_eq(haystack: &[u16], expected: &str) -> bool {
    let mut exp = expected.encode_utf16();
    for &c in haystack {
        match exp.next() {
            Some(e) if c == e => {}
            _ => return false,
        }
    }
    exp.next().is_none()
}

pub fn for_each_process(mut callback: impl FnMut(u32, &[u16]) -> bool) {
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                if !callback(entry.th32ProcessID, &entry.szExeFile[..len]) {
                    break;
                }
                entry.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
}
