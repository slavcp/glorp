use windows::Win32::{Foundation::*, System::Threading::*};

pub fn set(level: impl AsRef<str>) {
    let priority_class = match level.as_ref() {
        "High" => HIGH_PRIORITY_CLASS,
        "Above Normal" => ABOVE_NORMAL_PRIORITY_CLASS,
        "Below Normal" => BELOW_NORMAL_PRIORITY_CLASS,
        "Idle" => IDLE_PRIORITY_CLASS,
        _ => NORMAL_PRIORITY_CLASS,
    };

    unsafe {
        glorp_common::for_each_process(|pid, exe_slice| {
            if glorp_common::utf16_contains_ignore_ascii_case(exe_slice, "webview2")
                && let Ok(handle) = OpenProcess(PROCESS_ALL_ACCESS, false, pid)
            {
                SetPriorityClass(handle, priority_class).ok();
                CloseHandle(handle).ok();
            }
            true
        });
        SetPriorityClass(GetCurrentProcess(), priority_class).ok();
    }
}
