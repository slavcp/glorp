#![allow(non_camel_case_types, dead_code)]

use glorp_common::{CAPTURE_INFO_SIZE, CAPTURE_MAGIC, CAPTURE_VERSION, GlorpCaptureInfo, READER_ACTIVE, wide_str};
use std::sync::atomic::Ordering;
use windows::{
    Win32::{
        Foundation::*,
        System::{Memory::*, Threading::*},
    },
    core::*,
};

const SYNCHRONIZE: u32 = 0x0010_0000;

/// An open handle to one producer's capture state.
pub struct Session {
    pub pid: u32,
    pub mapping: HANDLE,
    pub frame_event: HANDLE,
    pub view: MEMORY_MAPPED_VIEW_ADDRESS,
    pub info: *mut GlorpCaptureInfo,
}

impl Session {
    /// Close handles + unmap. The producer's named objects vanish when their last handle closes.
    pub fn close(&mut self) {
        unsafe {
            if !self.view.Value.is_null() {
                let _ = UnmapViewOfFile(self.view);
            }
            if !self.mapping.0.is_null() {
                let _ = CloseHandle(self.mapping);
            }
            if !self.frame_event.0.is_null() {
                let _ = CloseHandle(self.frame_event);
            }
        }
    }
}

pub fn set_reader_active(s: &Session, on: bool) {
    unsafe {
        if !s.info.is_null() {
            let flags = &(*s.info).flags;
            if on {
                flags.fetch_or(READER_ACTIVE, Ordering::Relaxed);
            } else {
                flags.fetch_and(!READER_ACTIVE, Ordering::Relaxed);
            }
        }
    }
}

/// Try to open + validate the producer for `pid`. Returns a session on success (mapping mapped +
/// magic/version valid), otherwise `None` and nothing leaks.
fn try_attach(pid: u32) -> Option<Session> {
    unsafe {
        let info_name = wide_str(format!("GlorpCaptureInfo_{pid}"));
        let mapping = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(info_name.as_ptr())).ok()?;
        let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, CAPTURE_INFO_SIZE);
        if view.Value.is_null() {
            let _ = CloseHandle(mapping);
            return None;
        }
        let info = view.Value as *mut GlorpCaptureInfo;
        if (*info).magic.load(Ordering::Acquire) != CAPTURE_MAGIC || (*info).version.load(Ordering::Acquire) != CAPTURE_VERSION {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(mapping);
            return None;
        }

        crate::debug_print!("capture: producer discovered (pid {pid})");

        // Frame event is optional for correctness (we poll frame_counter), so a failure here is
        // non-fatal — pass a null/invalid handle.
        let event_name = wide_str(format!("GlorpCaptureFrame_{pid}"));
        let frame_event = OpenEventW(SYNCHRONIZATION_ACCESS_RIGHTS(SYNCHRONIZE), false, PCWSTR(event_name.as_ptr())).unwrap_or_default();

        Some(Session {
            pid,
            mapping,
            frame_event,
            view,
            info,
        })
    }
}

/// True if a process with `pid` currently exists (does not wait, needs no rights).
pub fn process_exists(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_ACCESS_RIGHTS(0), false, pid) else {
            return false;
        };
        let exists = !h.0.is_null();
        let _ = CloseHandle(h);
        exists
    }
}

/// Enumerate every `msedgewebview2.exe` and (re)attach to the one that publishes a valid capture
/// control block.
pub fn discover() -> Option<Session> {
    let mut found = None;
    glorp_common::for_each_process(|pid, exe_slice| {
        if glorp_common::utf16_eq(exe_slice, "msedgewebview2.exe")
            && let Some(s) = try_attach(pid)
        {
            found = Some(s);
            return false;
        }
        true
    });
    found
}
