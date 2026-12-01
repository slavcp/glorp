use anyhow::Context;
use glorp_common::{CAPTURE_INFO_SIZE, CAPTURE_MAGIC, CAPTURE_VERSION, GlorpCaptureInfo, READER_ACTIVE, pack_dims, wide_str};
use std::{
    ffi::c_void,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::{Memory::*, Threading::*},
    },
    core::*,
};

/// Raw pointer to the mapped control block, kept in an atomic so the hot present path can read
/// `READER_ACTIVE` without taking the (uncontended) state mutex. 0 = capture not initialized.
static INFO_PTR: AtomicU64 = AtomicU64::new(0);

const SWAPCHAIN_SWITCH_MAIN_TIMEOUT: Duration = Duration::from_millis(200);
const SWAPCHAIN_SWITCH_POPUP_TIMEOUT: Duration = Duration::from_millis(1500);
const PREVIOUS_TEX_GRACE: Duration = Duration::from_millis(250);

struct SharedTexSlot {
    tex: ID3D11Texture2D,
    /// Open NT handle (as `usize`) that keeps `GlorpCaptureTex_<pid>_<gen>` resolvable.
    handle: usize,
}

impl Drop for SharedTexSlot {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe {
                let _ = CloseHandle(HANDLE(self.handle as *mut _));
            }
        }
    }
}

struct Capture {
    pid: u32,
    main_swapchain: Option<usize>,
    last_main_present: Instant,
    view: usize,
    mapping: usize,
    frame_event: usize,
    current: Option<SharedTexSlot>,
    previous: Option<(SharedTexSlot, Instant)>,
    next_tex_gen: u64,
    /// The real D3D11 device/context from the WebView2 composition swap chain.
    device: Option<ID3D11Device>,
    context: Option<ID3D11DeviceContext>,
    cached_w: u32,
    cached_h: u32,
    cached_format: u32,
}

impl Drop for Capture {
    fn drop(&mut self) {
        crate::debug_print!("capture: dropping state for pid {}", self.pid);
        self.current = None;
        self.previous = None;
        unsafe {
            if self.view != 0 {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.view as *mut c_void,
                });
            }
            let mapping = HANDLE(self.mapping as *mut _);
            if !mapping.0.is_null() {
                let _ = CloseHandle(mapping);
            }
            let frame_event = HANDLE(self.frame_event as *mut _);
            if !frame_event.0.is_null() {
                let _ = CloseHandle(frame_event);
            }
        }
    }
}

static CAPTURE: LazyLock<Mutex<Option<Capture>>> = LazyLock::new(|| Mutex::new(None));

unsafe fn capture_init_inner(pid: u32) -> anyhow::Result<()> {
    unsafe {
        let info_name = wide_str(format!("GlorpCaptureInfo_{pid}"));
        let event_name = wide_str(format!("GlorpCaptureFrame_{pid}"));

        let mapping = CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            None,
            PAGE_READWRITE,
            0,
            CAPTURE_INFO_SIZE as u32,
            PCWSTR(info_name.as_ptr()),
        )
        .context("CreateFileMappingW failed")?;

        let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, CAPTURE_INFO_SIZE);
        if view.Value.is_null() {
            let _ = CloseHandle(mapping);
            anyhow::bail!("MapViewOfFile returned null");
        }

        // Zero, then stamp the producer-owned header fields.
        std::ptr::write_bytes(view.Value as *mut u8, 0, CAPTURE_INFO_SIZE);
        let info = &*(view.Value as *const GlorpCaptureInfo);
        info.magic.store(CAPTURE_MAGIC, Ordering::Release);
        info.version.store(CAPTURE_VERSION, Ordering::Release);

        let frame_event = CreateEventW(None, false, false, PCWSTR(event_name.as_ptr()))
            .context("CreateEventW failed")
            .inspect_err(|_| {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(mapping);
            })?;

        INFO_PTR.store(view.Value as u64, Ordering::Release);

        *CAPTURE.lock().unwrap() = Some(Capture {
            pid,
            main_swapchain: None,
            last_main_present: Instant::now(),
            view: view.Value as usize,
            mapping: mapping.0 as usize,
            frame_event: frame_event.0 as usize,
            current: None,
            previous: None,
            next_tex_gen: 1,
            device: None,
            context: None,
            cached_w: 0,
            cached_h: 0,
            cached_format: 0,
        });
        Ok(())
    }
}

/// Create the PID-scoped named control block + frame event and map the control block.
/// Best-effort & non-fatal: if anything fails, capture simply stays off and the existing
/// frame-timing feature keeps working. Called from `install_hooks()`.
pub fn capture_init() -> Option<u32> {
    let pid = unsafe { GetCurrentProcessId() };
    crate::debug_print!("capture: initialization started for pid {pid}");
    match unsafe { capture_init_inner(pid) } {
        Ok(()) => {
            crate::debug_print!("capture: initialized, pid {pid}");
            Some(pid)
        }
        Err(_e) => {
            crate::debug_print!("capture: {_e:#}");
            None
        }
    }
}

/// Called from the `CreateSwapChainForComposition` hook each time a (new) swap chain appears, so
/// we learn the real D3D11 device. `device` is `None` if the device could not be obtained here; the
/// present path will lazily re-fetch it from the swap chain.
pub fn capture_on_swapchain(_swapchain: *mut c_void, device: Option<ID3D11Device>) {
    if INFO_PTR.load(Ordering::Acquire) == 0 {
        return;
    }
    if let Ok(mut guard) = CAPTURE.lock()
        && let Some(c) = guard.as_mut()
    {
        crate::debug_print!("capture: swap chain changed, device available: {}", device.is_some());
        if device.is_some() {
            c.device = device;
            c.context = None;
        }
    }
}

fn create_shared_slot(device: &ID3D11Device, pid: u32, tex_gen: u64, w: u32, h: u32, format: u32) -> anyhow::Result<SharedTexSlot> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT(format as i32),
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0) as u32,
    };
    let mut tex: Option<ID3D11Texture2D> = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut tex)) }.context("CreateTexture2D failed")?;
    let tex = tex.context("CreateTexture2D returned null texture")?;

    // Versioned name prevents name collisions and missing-name races while OBS finishes opening the previous generation.
    let tex_name = wide_str(format!("GlorpCaptureTex_{pid}_{tex_gen}"));
    let res: IDXGIResource1 = tex.cast().context("texture cast to IDXGIResource1 failed")?;
    let shared_handle = unsafe { res.CreateSharedHandle(None, GENERIC_ALL.0, PCWSTR(tex_name.as_ptr())) }.context("CreateSharedHandle failed")?;

    crate::debug_print!("capture: shared texture ready gen={tex_gen} {w}x{h} format={format}");
    Ok(SharedTexSlot {
        tex,
        handle: shared_handle.0 as usize,
    })
}

/// Called from `present_hk` (after the original present, so the buffer is stable). Gated on
/// READER_ACTIVE: when no reader is attached this returns almost immediately.
pub fn capture_on_present(swapchain: *mut c_void) {
    let info_ptr = INFO_PTR.load(Ordering::Acquire);
    if info_ptr == 0 {
        return;
    }
    // Fast path — no reader attached: zero capture work.
    let info = unsafe { &*(info_ptr as *const GlorpCaptureInfo) };
    if info.flags.load(Ordering::Relaxed) & READER_ACTIVE == 0 {
        return;
    }

    if let Ok(mut guard) = CAPTURE.lock() {
        let Some(c) = guard.as_mut() else { return };
        let now = Instant::now();

        if let Some((_, expires)) = c.previous.as_ref()
            && now >= *expires
        {
            c.previous = None;
        }

        let sc_ptr = swapchain as usize;
        if let Some(main_sc) = c.main_swapchain
            && sc_ptr != main_sc
            && now.duration_since(c.last_main_present) < SWAPCHAIN_SWITCH_MAIN_TIMEOUT
        {
            return;
        }

        // Learn active dims/format from the live back buffer. We borrow (not own) the WebView2
        // swap-chain pointer so we never release a reference that isn't ours.
        let Some(sc) = (unsafe { IDXGISwapChain1::from_raw_borrowed(&swapchain) }) else {
            return;
        };
        let Ok(back) = (unsafe { sc.GetBuffer::<ID3D11Texture2D>(0) }) else {
            return;
        };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { back.GetDesc(&mut desc) };

        let w = desc.Width;
        let h = desc.Height;
        let fmt = desc.Format.0 as u32;
        if w == 0 || h == 0 {
            return;
        }

        let mut switched_swapchain = false;
        if let Some(main_sc) = c.main_swapchain {
            if sc_ptr != main_sc {
                let timeout = if w >= 600 && h >= 600 {
                    SWAPCHAIN_SWITCH_MAIN_TIMEOUT
                } else {
                    SWAPCHAIN_SWITCH_POPUP_TIMEOUT
                };
                if now.duration_since(c.last_main_present) < timeout {
                    return;
                }
                crate::debug_print!("capture: main swapchain silent, updating to {sc_ptr:#x} ({w}x{h})");
                c.main_swapchain = Some(sc_ptr);
                switched_swapchain = true;
            }
        } else {
            c.main_swapchain = Some(sc_ptr);
        }

        c.last_main_present = now;

        // Device must be the real one; lazily fetch from the swap chain if not yet known.
        if c.device.is_none()
            && let Ok(dev) = unsafe { sc.GetDevice::<ID3D11Device>() }
        {
            c.device = Some(dev);
            c.context = None;
        }

        let Some(device) = c.device.as_ref() else { return };
        if c.context.is_none()
            && let Ok(ctx) = unsafe { device.GetImmediateContext() }
        {
            c.context = Some(ctx);
        }
        let Some(context) = c.context.as_ref() else { return };

        let need_new_tex = switched_swapchain || c.current.is_none() || c.cached_w != w || c.cached_h != h || c.cached_format != fmt;
        let mut publish_gen = None;

        if need_new_tex {
            let tex_gen = c.next_tex_gen;
            match create_shared_slot(device, c.pid, tex_gen, w, h, fmt) {
                Ok(slot) => {
                    // Keep the outgoing generation alive briefly so an in-flight OBS open does not drop a frame.
                    if let Some(old) = c.current.replace(slot) {
                        c.previous = Some((old, now + PREVIOUS_TEX_GRACE));
                    }
                    c.next_tex_gen = tex_gen + 1;
                    c.cached_w = w;
                    c.cached_h = h;
                    c.cached_format = fmt;
                    publish_gen = Some(tex_gen);
                }
                Err(_e) => {
                    crate::debug_print!("capture: shared texture setup skipped: {_e:#}");
                    return;
                }
            }
        }

        let Some(slot) = c.current.as_ref() else { return };

        // Copy and submit immediately on this device before publishing a new generation or frame.
        unsafe {
            context.CopyResource(&slot.tex, &back);
            context.Flush();
        }

        if let Some(tex_gen) = publish_gen {
            info.dims.store(pack_dims(w, h), Ordering::Release);
            info.format.store(fmt, Ordering::Release);
            info.tex_gen.store(tex_gen, Ordering::Release);
        }

        // Signal a fresh, safe-to-copy frame and advance the counter.
        info.frame_counter.fetch_add(1, Ordering::Release);
        unsafe {
            let _ = SetEvent(HANDLE(c.frame_event as *mut _));
        }
    }
}

/// Best-effort cleanup on `DLL_PROCESS_DETACH`. Dropping the state closes the kernel handles and
/// releases the COM objects; named objects vanish when their last handle closes (process exit too).
pub fn capture_cleanup() {
    crate::debug_print!("capture: cleanup started");
    INFO_PTR.store(0, Ordering::Release);
    if let Ok(mut guard) = CAPTURE.lock() {
        *guard = None;
    }
    crate::debug_print!("capture: cleanup completed");
}
