use windows::Win32::UI::WindowsAndMessaging::WM_USER;

pub const DISCORD_CLIENT_ID: &str = "1366441319890948136";
#[cfg(feature = "auto-update")]
pub const UPDATE_URL: &str = "https://api.github.com/repos/slavcp/glorp/releases/latest";
#[cfg(feature = "auto-update")]
pub const JS_VERSION_URL: &str = "https://raw.githubusercontent.com/slavcp/glorp/master/target/bundle_version";
#[cfg(feature = "auto-update")]
pub const JS_BUNDLE_URL: &str = "https://raw.githubusercontent.com/slavcp/glorp/master/target/bundle.js";
pub const INSTANCE_MUTEX: &str = "Global\\7e0f405e-fe65-493a-acf0-9719b85697cd";
pub const WM_MINOR_UPDATE_READY: u32 = WM_USER + 5;
pub const WM_PING_RESULT: u32 = WM_USER + 6;
pub const WM_DOWNLOAD_PROMPT: u32 = WM_USER + 7;

pub const DEFAULT_BLOCKLIST: &str = r#"[
	"*://*.pollfish.com/*",
	"*://*.paypalobjects.com/*",
	"*://c.amazon-adsystem.com/*",
  "*://config.aps.amazon-adsystem.com/*",
  "*://securepubads.g.doubleclick.net/*",
  "*://cookiepro.com/*",
  "*://*.cookiepro.com/*",
  "*://cdn.ravenjs.com/*",
  "*://*.poll.fish/*",
  "*://*.paypal.com/*",
  "*://*.twitter.com/*",
  "*://*.youtube.com/*",
  "*://*.doubleclick.net/*",
  "*://unpkg.com/web3*",
  "*://storage.googleapis.com/pollfish_production/*",
  "*://*.googletagmanager.com/*",
  "*://apis.google.com/js/platform.js",
  "*://imasdk.googleapis.com/*",
  "*://*.googlesyndication.com/*",
  "*://www.google-analytics.com/*",
  "*://krunker.io/manifest.json*",
  "*://krunker.io/css/google-play.css*",
  "*://krunker.io/img/btc_icn.png*",
  "*://krunker.io/img/app_1.png*",
  "*://krunker.io/img/app_0.png.png*",
  "*://krunker.io/libs/chart.bundle*",
  "*://krunker.io/img/muzflash.png*",
  "*://krunker.io/service-worker.js*",
  "*://krunker.io/libs/fflate*",
  "*://krunker.io/libs/purejscarousel*",
  "*://assets.krunker.io/sound/ambient_*",
  "*://assets.krunker.io/models/clouds_0.obj*",
  "*://krunker.io/img/client.png*",
  "*://krunker.io/libs/nipplejs.min.js*",
  "*://user-assets.krunker.io/60585/*",
  "*://fran-cdn.frvr.com/prebid*",
  "*://cdn.frvr.com/fran/prebid*",
  "*://krunker.io/libs/anzu.js*",
  "*://user-assets.krunker.io/61822/model.obj*",
  "*://user-assets.krunker.io/61818/model.obj*",
  "*://user-assets.krunker.io/61814/model.obj*",
  "*://user-assets.krunker.io/61824/model.obj*",
  "*://user-assets.krunker.io/61815/model.obj*",
  "*://user-assets.krunker.io/61820/model.obj*",
  "*://user-assets.krunker.io/61821/model.obj*",
  "*://user-assets.krunker.io/61806/model.obj*",
  "*://user-assets.krunker.io/61823/model.obj*"
]"#;

// --enable-unsafe-swiftshader is required on Chromium 148+ so gpu_init preloads vk_swiftshader.dll (render.dll)
pub const DEFAULT_FLAGS: &str = r#"[
  "--disable-features=NativeNotifications,MediaRouter,msSmartScreenProtection,CalculateNativeWinOcclusion,UseEcoQoSForBackgroundProcess,ThrottleMainFrameTo60Hz,IntensiveWakeUpThrottling,DeferRendererTasksAfterInput",
  "--enable-features=DXGIWaitableSwapChain,DXGISwapChainPresentInterval0",
  "--ui-disable-partial-swap",
  "--disable-gpu-sandbox",
  "--ignore-gpu-blocklist",
  "--enable-gpu-rasterization",
  "--enable-webgl-draft-extensions",
  "--enable-unsafe-webgpu",
  "--enable-unsafe-swiftshader",
  "--disable-2d-canvas-clip-aa",
  "--disable-composited-antialiasing",
  "--disable-software-rasterizer",
  "--disable-gpu-watchdog",
  "--disable-background-timer-throttling",
  "--disable-renderer-backgrounding",
  "--disable-backgrounding-occluded-windows",
  "--disable-best-effort-tasks",
  "--raise-timer-frequency",
  "--enable-future-v8-vm-features",
  "--no-pings",
  "--disable-logging",
  "--disable-hang-monitor",
  "--disable-breakpad",
  "--disable-in-process-stack-traces",
  "--disable-component-update",
  "--autoplay-policy=no-user-gesture-required",
  "--overscroll-history-navigation=0"
]"#;
