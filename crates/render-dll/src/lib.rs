use anyhow::Context;
pub use glorp_common::debug_print;
use glorp_common::{FRAME_TIMING_NAME, SharedTimingState};
use minhook::MinHook;
use std::{
    cell,
    collections::HashMap,
    ffi::c_void,
    mem,
    sync::{
        LazyLock, Mutex, OnceLock, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
};
use windows::Win32::{
    Foundation::*,
    Graphics::{
        Direct3D::*,
        Direct3D11::*,
        Dxgi::{Common::*, *},
    },
    System::{
        LibraryLoader::*,
        Memory::*,
        SystemServices::{DLL_PROCESS_ATTACH, DLL_PROCESS_DETACH},
        Threading::*,
    },
};
use windows::core::{BOOL, HRESULT, Interface, PCWSTR, w};

mod capture;

type CreateSwapchainFn = unsafe extern "system" fn(*mut c_void, *mut c_void, *const DXGI_SWAP_CHAIN_DESC1, *mut c_void, *mut *mut c_void) -> HRESULT;
type PresentFn = unsafe extern "system" fn(*mut c_void, u32, DXGI_PRESENT, *const DXGI_PRESENT_PARAMETERS) -> HRESULT;

// Thread-safe wrapper for Win32 kernel handles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
struct SendHandle(pub HANDLE);

unsafe impl Send for SendHandle {}
unsafe impl Sync for SendHandle {}

fn get_idxgi() -> anyhow::Result<(IDXGIFactory2, IDXGISwapChain1)> {
    unsafe {
        // make a dummy factory and dummy swap chain for the vtable
        let mut device: Option<ID3D11Device> = None;

        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_SINGLETHREADED,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;

        let device = device.context("D3D11CreateDevice returned null device")?;

        let dxgi_device: IDXGIDevice = device.cast()?;
        let dxgi_adapter: IDXGIAdapter = dxgi_device.GetAdapter()?;
        let factory: IDXGIFactory2 = dxgi_adapter.GetParent()?;

        let swap_chain: IDXGISwapChain1 = factory.CreateSwapChainForComposition(
            &dxgi_device,
            &DXGI_SWAP_CHAIN_DESC1 {
                Width: 1,
                Height: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: BOOL(0),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            },
            None,
        )?;

        Ok((factory, swap_chain))
    }
}

static ORIGINAL_CREATE_SWAPCHAIN: OnceLock<CreateSwapchainFn> = OnceLock::new();
static ORIGINAL_PRESENT: OnceLock<PresentFn> = OnceLock::new();
static PRESENT_HOOK_LOCK: Mutex<()> = Mutex::new(());

static WAIT_HANDLE: LazyLock<RwLock<HashMap<usize, SendHandle>>> = LazyLock::new(|| RwLock::new(HashMap::new()));
static WAIT_HANDLE_GENERATION: AtomicU64 = AtomicU64::new(0);

static SHARED_MEM_PTR: AtomicU64 = AtomicU64::new(0);
static MISSING_TIMING_MAPPING_LOGGED: AtomicBool = AtomicBool::new(false);

static GLOBAL_LIMIT_CLOCK: LazyLock<RwLock<Option<std::time::Instant>>> = LazyLock::new(|| RwLock::new(None));
static MAIN_SWAPCHAIN_CREATED: AtomicBool = AtomicBool::new(false);

unsafe fn ensure_present_hook(swap_chain: &IDXGISwapChain1) -> anyhow::Result<()> {
    if ORIGINAL_PRESENT.get().is_some() {
        return Ok(());
    }
    let _guard = PRESENT_HOOK_LOCK.lock().unwrap();
    if ORIGINAL_PRESENT.get().is_some() {
        return Ok(());
    }
    unsafe {
        let present_target = swap_chain.vtable().Present1 as *mut c_void;
        let original_present = MinHook::create_hook(present_target, present_hk as *mut c_void).map_err(|e| anyhow::anyhow!("Present1 hook failed: {e:?}"))?;
        debug_print!("render: Present1 hook created, trampoline={original_present:p}");
        #[allow(clippy::missing_transmute_annotations)]
        let _ = ORIGINAL_PRESENT.set(mem::transmute(original_present));
        MinHook::enable_hook(present_target).map_err(|e| anyhow::anyhow!("enable Present1 hook failed: {e:?}"))?;
        debug_print!("render: Present1 hook enabled");
    }
    Ok(())
}

unsafe fn install_hooks() -> anyhow::Result<()> {
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, FRAME_TIMING_NAME).context("GlorpFrameTiming mapping absent")?;
        debug_print!("render: opened frame timing mapping={mapping:?}");
        let ptr = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, size_of::<SharedTimingState>());
        let _ = CloseHandle(mapping);
        if !ptr.Value.is_null() {
            SHARED_MEM_PTR.store(ptr.Value as u64, Ordering::Release);
            debug_print!("render: mapped frame timing state={:?}", ptr.Value);
        } else {
            debug_print!("render: MapViewOfFile for frame timing returned null");
        }

        if let Some(capture_pid) = capture::capture_init()
            && !ptr.Value.is_null()
        {
            let shared = &*(ptr.Value as *const SharedTimingState);
            shared.capture_pid.store(capture_pid, Ordering::Release);
        }

        // Hook CreateSwapChainForComposition via CreateDXGIFactory1 first (<1ms, no D3D11CreateDevice stall)
        // so the hook is active before Chromium creates the initial WebView2 composition swap chain.
        let factory: IDXGIFactory2 = CreateDXGIFactory1().context("CreateDXGIFactory1 failed")?;
        let create_swapchain_target = factory.vtable().CreateSwapChainForComposition as *mut c_void;
        let original_create_swapchain = MinHook::create_hook(create_swapchain_target, create_swapchain_hk as *mut c_void)
            .map_err(|e| anyhow::anyhow!("CreateSwapChainForComposition hook failed: {e:?}"))?;
        debug_print!("render: swap-chain hook created, trampoline={original_create_swapchain:p}");
        #[allow(clippy::missing_transmute_annotations)]
        let _ = ORIGINAL_CREATE_SWAPCHAIN.set(mem::transmute(original_create_swapchain));
        MinHook::enable_hook(create_swapchain_target).map_err(|e| anyhow::anyhow!("cannot enable swap-chain hook: {e:?}"))?;
        debug_print!("render: CreateSwapChainForComposition hook enabled");

        if ORIGINAL_PRESENT.get().is_none() {
            debug_print!("render: creating dummy D3D11 objects for Present1 discovery");
            let (_dummy_factory, swap_chain) = get_idxgi().context("failed to create dummy D3D11 objects")?;
            ensure_present_hook(&swap_chain)?;
        }

        Ok(())
    }
}

fn attach(module: HMODULE) {
    debug_print!("render: attach started, pid={}", unsafe { GetCurrentProcessId() });
    if let Err(_e) = unsafe { install_hooks() } {
        debug_print!("render: {_e:#}, unloading");
        unsafe { FreeLibraryAndExitThread(module, 0) };
    }
    debug_print!("render: attach completed");
}

unsafe extern "system" fn create_swapchain_hk(
    this: *mut c_void,
    pdevice: *mut c_void,
    pdesc: *const DXGI_SWAP_CHAIN_DESC1,
    prestricttooutput: *mut c_void,
    ppswapchain: *mut *mut c_void,
) -> HRESULT {
    unsafe {
        let Some(original_fn) = ORIGINAL_CREATE_SWAPCHAIN.get().copied() else {
            return E_UNEXPECTED;
        };

        if (*pdesc).Width < 600 || (*pdesc).Height < 600 || MAIN_SWAPCHAIN_CREATED.load(Ordering::Acquire) {
            let result = original_fn(this, pdevice, pdesc, prestricttooutput, ppswapchain);

            if result.is_ok() && !ppswapchain.is_null() {
                if ORIGINAL_PRESENT.get().is_none()
                    && let Some(swap_chain) = IDXGISwapChain1::from_raw_borrowed(&*ppswapchain)
                {
                    let _ = ensure_present_hook(swap_chain);
                }

                // new swapchain creation can be on the same address as a destroyed one, so purge stale wait handle
                if let Some(old_handle) = WAIT_HANDLE.write().unwrap().remove(&(*ppswapchain as usize)) {
                    if !old_handle.0.is_invalid() {
                        let _ = CloseHandle(old_handle.0);
                    }
                    debug_print!("render: purged stale wait handle for reused swapchain address {:?}", *ppswapchain);
                    // bump when WAIT_HANDLE changes so the per-thread caches in present_hk drop stale entries
                    WAIT_HANDLE_GENERATION.fetch_add(1, Ordering::Release);
                }
            }
            return result;
        }
        debug_print!(
            "render: CreateSwapChainForComposition called original={}x{} buffers={} format={} usage={:#x} flags={:#x}",
            (*pdesc).Width,
            (*pdesc).Height,
            (*pdesc).BufferCount,
            (*pdesc).Format.0,
            (*pdesc).BufferUsage.0,
            (*pdesc).Flags
        );
        let mut desc = *pdesc;
        desc.BufferUsage |= DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount = 2; // 2 is the minimum
        desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL; // discard crashes
        desc.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
        // desc.Scaling = DXGI_SCALING_NONE; // this crashes
        desc.Flags = (DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 | DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0) as u32;

        let result = original_fn(this, pdevice, &desc, prestricttooutput, ppswapchain);
        if let Err(_e) = result.ok() {
            debug_print!("Failed to create swap chain: {:#X} - {}", result.0, _e);
            return result;
        }

        MAIN_SWAPCHAIN_CREATED.store(true, Ordering::Release);
        debug_print!("render: swap chain created pointer={:?}", *ppswapchain);
        let sc_raw = *ppswapchain;
        let Some(swap_chain) = IDXGISwapChain1::from_raw_borrowed(&sc_raw) else {
            return result;
        };
        let _ = ensure_present_hook(swap_chain);

        // Learn the real D3D11 device from this swap chain and hand it to the capture module
        // (it invalidates any shared texture so it is re-created against this swap chain).
        let device = match swap_chain.GetDevice::<ID3D11Device>() {
            Ok(device) => {
                debug_print!("render: acquired D3D11 device from swap chain");
                Some(device)
            }
            Err(_error) => {
                debug_print!("render: failed to acquire swap-chain D3D11 device: {_error}");
                None
            }
        };
        capture::capture_on_swapchain(sc_raw, device);
        if let Ok(swap_chain2) = swap_chain.cast::<IDXGISwapChain2>() {
            swap_chain2
                .SetMaximumFrameLatency(1)
                .unwrap_or_else(|_e| debug_print!("Failed to set latency: {:?}", _e));

            let waitable_obj = swap_chain2.GetFrameLatencyWaitableObject();
            debug_print!("render: frame-latency waitable object={waitable_obj:?}");
            {
                let mut guard = WAIT_HANDLE.write().unwrap();
                if let Some(old_handle) = guard.insert(sc_raw as usize, SendHandle(waitable_obj))
                    && !old_handle.0.is_invalid()
                {
                    debug_print!("render: closing replaced swapchain wait handle={:?}", old_handle.0);
                    let _ = CloseHandle(old_handle.0);
                }
                WAIT_HANDLE_GENERATION.fetch_add(1, Ordering::Release);
            }
        } else {
            debug_print!("render: swap chain does not expose IDXGISwapChain2");
        }
        result
    }
}

#[link(name = "Avrt")]
unsafe extern "system" {
    fn AvSetMmThreadCharacteristicsW(task_name: PCWSTR, task_index: *mut u32) -> HANDLE;
}

unsafe extern "system" fn present_hk(
    p_this: *mut c_void,
    sync_interval: u32,
    mut present_flags: DXGI_PRESENT,
    p_present_parameters: *const DXGI_PRESENT_PARAMETERS,
) -> HRESULT {
    let Some(original_present) = ORIGINAL_PRESENT.get().copied() else {
        return E_UNEXPECTED;
    };

    let ptr = SHARED_MEM_PTR.load(Ordering::Acquire);
    if ptr == 0 {
        if !MISSING_TIMING_MAPPING_LOGGED.swap(true, Ordering::Relaxed) {
            debug_print!("render: Present1 running without GlorpFrameTiming mapping; timing, limiter, and capture path bypassed");
        }
        return unsafe { original_present(p_this, sync_interval, present_flags, p_present_parameters) };
    }

    thread_local! {
        static INITIALIZED: cell::Cell<bool> = const { cell::Cell::new(false) };
        static LAST_PRESENT: cell::Cell<Option<std::time::Instant>> = const { cell::Cell::new(None) };
        static FRAME_NS_EMA: cell::Cell<u64> = const { cell::Cell::new(0) };
        static DIAGNOSTIC_START: cell::Cell<Option<std::time::Instant>> = const { cell::Cell::new(None) };
        static DIAGNOSTIC_PRESENTS: cell::Cell<u64> = const { cell::Cell::new(0) };
        static DIAGNOSTIC_MAX_FRAME_NS: cell::Cell<u64> = const { cell::Cell::new(0) };

        static CACHED_WAIT_HANDLES: std::cell::RefCell<HashMap<usize, SendHandle>> = std::cell::RefCell::new(HashMap::new());
        static CACHED_WAIT_GENERATION: cell::Cell<u64> = const { cell::Cell::new(0) };
        static WAIT_TIMEOUT_STREAK: cell::Cell<u32> = const { cell::Cell::new(0) };

        // per-thread perf accounting for wall-clock time matching help me debug, but can be removed
        static PERF_WINDOW_START: cell::Cell<Option<std::time::Instant>> = const { cell::Cell::new(None) };
        static PERF_PRESENTS: cell::Cell<u64> = const { cell::Cell::new(0) };
        static PERF_WAIT_NS: cell::Cell<u64> = const { cell::Cell::new(0) };
        static PERF_WAIT_MAX_NS: cell::Cell<u64> = const { cell::Cell::new(0) };
        static PERF_PRESENT_NS: cell::Cell<u64> = const { cell::Cell::new(0) };
        static PERF_PRESENT_MAX_NS: cell::Cell<u64> = const { cell::Cell::new(0) };
        static PERF_TIMEOUTS: cell::Cell<u64> = const { cell::Cell::new(0) };
    }
    if !INITIALIZED.get() {
        let mut task_index = 0u32;
        let _avrt_handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Games"), &mut task_index) };
        debug_print!(
            "render: present thread initialized id={} avrt_handle={_avrt_handle:?} task_index={task_index}",
            unsafe { GetCurrentThreadId() }
        );
        INITIALIZED.set(true);
    }

    unsafe {
        let generation = WAIT_HANDLE_GENERATION.load(Ordering::Acquire);
        let handle_opt = CACHED_WAIT_HANDLES.with(|cache| {
            let mut map = cache.borrow_mut();
            if CACHED_WAIT_GENERATION.get() != generation {
                map.clear();
                CACHED_WAIT_GENERATION.set(generation);
            }
            if let Some(&h) = map.get(&(p_this as usize)) {
                Some(h)
            } else {
                let h = WAIT_HANDLE.read().unwrap().get(&(p_this as usize)).copied();
                if let Some(h) = h {
                    map.insert(p_this as usize, h);
                }
                h
            }
        });

        // track main swapchain only so the EMA and Present FPS aren't polluted
        if handle_opt.is_some() {
            LAST_PRESENT.with(|last| {
                let now = std::time::Instant::now();
                if let Some(prev) = last.get() {
                    let frame_ns = now.duration_since(prev).as_nanos() as u64;
                    if cfg!(feature = "verbose-logs") {
                        DIAGNOSTIC_MAX_FRAME_NS.set(DIAGNOSTIC_MAX_FRAME_NS.get().max(frame_ns));
                    }
                    FRAME_NS_EMA.with(|avg| {
                        let next = if avg.get() == 0 { frame_ns } else { (avg.get() * 31 + frame_ns) / 32 };
                        avg.set(next);
                        let shared = &*(ptr as *const SharedTimingState);
                        // back-to-back presents can land within timer resolution so keep the div safe
                        let fps = 1_000_000_000u64.checked_div(next).unwrap_or(0);

                        shared.frame_ns.store(next, Ordering::Relaxed);
                        shared.fps.store(fps, Ordering::Relaxed);
                    });
                }

                last.set(Some(now));
                if cfg!(feature = "verbose-logs") {
                    DIAGNOSTIC_PRESENTS.set(DIAGNOSTIC_PRESENTS.get().wrapping_add(1));
                    let diagnostic_start = DIAGNOSTIC_START.get().unwrap_or_else(|| {
                        DIAGNOSTIC_START.set(Some(now));
                        now
                    });
                    if now.duration_since(diagnostic_start) >= std::time::Duration::from_secs(10) {
                        let ema_ns = FRAME_NS_EMA.get();
                        let ema_fps = 1_000_000_000u64.checked_div(ema_ns).unwrap_or(0);
                        let target_fps = (*(ptr as *const SharedTimingState)).target_fps.load(Ordering::Relaxed);
                        let has_wait_handle = WAIT_HANDLE.read().unwrap().contains_key(&(p_this as usize));
                        debug_print!(
                            "render: 10s stats thread_id={} presents={} ema_fps={} ema_ms={:.3} max_frame_ms={:.3} target_fps={} wait_handle={}",
                            GetCurrentThreadId(),
                            DIAGNOSTIC_PRESENTS.get(),
                            ema_fps,
                            ema_ns as f64 / 1_000_000.0,
                            DIAGNOSTIC_MAX_FRAME_NS.get() as f64 / 1_000_000.0,
                            target_fps,
                            has_wait_handle
                        );
                        DIAGNOSTIC_START.set(Some(now));
                        DIAGNOSTIC_PRESENTS.set(0);
                        DIAGNOSTIC_MAX_FRAME_NS.set(0);
                    }
                }
            });
        }

        let wait_started = std::time::Instant::now();
        if let Some(h) = handle_opt {
            // drop handle if the wait fails or times out repeatedly
            let wait_result = WaitForSingleObjectEx(h.0, 100, false);
            let drop_handle = if wait_result == WAIT_FAILED {
                true
            } else if wait_result == WAIT_TIMEOUT {
                if cfg!(feature = "verbose-logs") {
                    PERF_TIMEOUTS.set(PERF_TIMEOUTS.get() + 1);
                }
                let streak = WAIT_TIMEOUT_STREAK.get() + 1;
                WAIT_TIMEOUT_STREAK.set(streak);
                streak >= 3
            } else {
                WAIT_TIMEOUT_STREAK.set(0);
                false
            };
            if drop_handle {
                debug_print!("render: dropping unresponsive wait handle for swapchain {p_this:?} result={wait_result:?}");
                WAIT_TIMEOUT_STREAK.set(0);
                if let Some(old_handle) = WAIT_HANDLE.write().unwrap().remove(&(p_this as usize))
                    && !old_handle.0.is_invalid()
                {
                    let _ = CloseHandle(old_handle.0);
                }
                WAIT_HANDLE_GENERATION.fetch_add(1, Ordering::Release);
            }
        }
        let wait_ns = if cfg!(feature = "verbose-logs") {
            wait_started.elapsed().as_nanos() as u64
        } else {
            0
        };

        // limiter (main swapchain only)
        let target_fps = (*(ptr as *const SharedTimingState)).target_fps.load(Ordering::Relaxed);
        if handle_opt.is_some()
            && let Some(nanos) = 1_000_000_000u64.checked_div(target_fps)
        {
            let target_frame_time = std::time::Duration::from_nanos(nanos);
            let now = std::time::Instant::now();
            let prev_opt = { *GLOBAL_LIMIT_CLOCK.read().unwrap() };

            let deadline = match prev_opt {
                Some(prev) => prev + target_frame_time,
                None => now,
            };
            if now < deadline {
                let remaining = deadline - now;
                debug_print!(
                    "render: limiter active on thread_id={} sleeping {:.2}ms to maintain target_fps={}",
                    GetCurrentThreadId(),
                    remaining.as_secs_f64() * 1000.0,
                    target_fps
                );
                // spin the last ~1ms for accuracy
                if remaining > std::time::Duration::from_millis(2) {
                    thread::sleep(remaining - std::time::Duration::from_millis(1));
                }
                while std::time::Instant::now() < deadline {
                    std::hint::spin_loop();
                }
            }

            // make sure sleep doesn't overshoot by scheduling next frame from deadline and not wakeup
            let after = std::time::Instant::now();
            let next_ref = if after.duration_since(deadline) > target_frame_time {
                after
            } else {
                deadline
            };
            *GLOBAL_LIMIT_CLOCK.write().unwrap() = Some(next_ref);
        }
        // end of limiter

        // if the DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING swapchain was created with ALLOW_TEARING, we can present with it.
        // otheriwse it would fail with DXGI_ERROR_INVALID_CALL
        if sync_interval == 0 && handle_opt.is_some() {
            present_flags |= DXGI_PRESENT_ALLOW_TEARING;
        }
        let present_started = std::time::Instant::now();
        let mut hr = original_present(p_this, sync_interval, present_flags, p_present_parameters);
        if hr.is_err() && (present_flags.0 & DXGI_PRESENT_ALLOW_TEARING.0) != 0 {
            debug_print!("Present failed with tearing flag: {:#X}, retrying fallback", hr.0);
            let fallback_flags = DXGI_PRESENT(present_flags.0 & !DXGI_PRESENT_ALLOW_TEARING.0);
            hr = original_present(p_this, sync_interval, fallback_flags, p_present_parameters);
            debug_print!("render: Present fallback result={:#X}", hr.0);
        }

        // OBS capture (producer side): run after the original present so the back buffer is
        // stable before the CopyResource — gated internally on READER_ACTIVE.
        capture::capture_on_present(p_this);

        if cfg!(feature = "verbose-logs") {
            let present_ns = present_started.elapsed().as_nanos() as u64;
            // report stalls (maybe it helps some other dev one day)
            if wait_ns > 50_000_000 || present_ns > 50_000_000 {
                debug_print!(
                    "render: STALL thread={} swapchain={:?} wait_ms={:.1} present_ms={:.1} hr={:#X} had_handle={}",
                    GetCurrentThreadId(),
                    p_this,
                    wait_ns as f64 / 1_000_000.0,
                    present_ns as f64 / 1_000_000.0,
                    hr.0,
                    handle_opt.is_some()
                );
            }
            PERF_PRESENTS.set(PERF_PRESENTS.get() + 1);
            PERF_WAIT_NS.set(PERF_WAIT_NS.get() + wait_ns);
            PERF_WAIT_MAX_NS.set(PERF_WAIT_MAX_NS.get().max(wait_ns));
            PERF_PRESENT_NS.set(PERF_PRESENT_NS.get() + present_ns);
            PERF_PRESENT_MAX_NS.set(PERF_PRESENT_MAX_NS.get().max(present_ns));
            let window_start = PERF_WINDOW_START.get().unwrap_or_else(|| {
                let now = std::time::Instant::now();
                PERF_WINDOW_START.set(Some(now));
                now
            });
            if window_start.elapsed() >= std::time::Duration::from_secs(5) {
                let n = PERF_PRESENTS.get().max(1);
                debug_print!(
                    "render: perf thread={} swapchain={:?} presents={} fps={:.0} wait_avg_ms={:.2} wait_max_ms={:.1} present_avg_ms={:.2} present_max_ms={:.1} timeouts={} had_handle={}",
                    GetCurrentThreadId(),
                    p_this,
                    n,
                    n as f64 / window_start.elapsed().as_secs_f64(),
                    PERF_WAIT_NS.get() as f64 / n as f64 / 1_000_000.0,
                    PERF_WAIT_MAX_NS.get() as f64 / 1_000_000.0,
                    PERF_PRESENT_NS.get() as f64 / n as f64 / 1_000_000.0,
                    PERF_PRESENT_MAX_NS.get() as f64 / 1_000_000.0,
                    PERF_TIMEOUTS.get(),
                    handle_opt.is_some()
                );
                PERF_WINDOW_START.set(Some(std::time::Instant::now()));
                PERF_PRESENTS.set(0);
                PERF_WAIT_NS.set(0);
                PERF_WAIT_MAX_NS.set(0);
                PERF_PRESENT_NS.set(0);
                PERF_PRESENT_MAX_NS.set(0);
                PERF_TIMEOUTS.set(0);
            }
        }

        hr
    }
}

#[unsafe(no_mangle)]
extern "system" fn DllMain(_: HINSTANCE, call_reason: u32, lpv_reserved: *mut c_void) -> BOOL {
    if call_reason == DLL_PROCESS_ATTACH {
        debug_print!("render: DLL_PROCESS_ATTACH, spawning initialization thread");
        unsafe {
            let mut module = HMODULE::default();
            if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, PCWSTR(DllMain as *const () as *const u16), &mut module).is_ok() {
                let module_raw = module.0 as usize;
                thread::spawn(move || attach(HMODULE(module_raw as *mut c_void)));
            }
        }
    } else if call_reason == DLL_PROCESS_DETACH && lpv_reserved.is_null() {
        debug_print!("render: DLL_PROCESS_DETACH, cleaning capture state and handles");
        capture::capture_cleanup();
        unsafe {
            let mem_ptr = SHARED_MEM_PTR.swap(0, Ordering::AcqRel);
            if mem_ptr != 0 {
                let shared = &*(mem_ptr as *const SharedTimingState);
                let _ = shared.capture_pid.compare_exchange(GetCurrentProcessId(), 0, Ordering::AcqRel, Ordering::Relaxed);
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: mem_ptr as *mut c_void });
            }
            let mut guard = WAIT_HANDLE.write().unwrap();
            for (sc, handle) in guard.drain() {
                if !handle.0.is_invalid() {
                    debug_print!("render: closing handle {:?} for swapchain {:#x}", handle.0, sc);
                    let _ = CloseHandle(handle.0);
                }
            }
        }
    }
    BOOL(1)
}
