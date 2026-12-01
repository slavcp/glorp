use crate::{constants, utils::create_utf_string};
use std::{env, ffi::c_void, process, sync::mpsc};
use windows::{
    Win32::Foundation::*,
    Win32::System::{DataExchange::COPYDATASTRUCT, Threading::CreateMutexW},
    Win32::UI::WindowsAndMessaging::*,
    core::*,
};

pub fn init_packaged() {
    #[cfg(feature = "packaged")]
    {
        if let Err(e) = set_panic_hook() {
            eprintln!("failed to set panic hook: {e:#}");
        }
        if let Err(e) = installer_cleanup() {
            eprintln!("failed to clean up installer files: {e:#}");
        }
    }
}

pub fn start_update_checker() -> Option<mpsc::Receiver<String>> {
    #[cfg(feature = "auto-update")]
    {
        if !crate::utils::config("checkUpdates", true) {
            return None;
        }
        let (tx, rx) = mpsc::channel::<String>();
        let main_thread_id = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
        std::thread::spawn(move || {
            if let Err(e) = check_major_update() {
                eprintln!("major update check failed: {e:#}");
            }
            match check_minor_update() {
                Ok(Some(new_js)) => {
                    tx.send(new_js).ok();
                    unsafe {
                        let _ = PostThreadMessageW(main_thread_id, constants::WM_MINOR_UPDATE_READY, WPARAM(0), LPARAM(0));
                    }
                }
                Ok(None) => {}
                Err(e) => eprintln!("minor update check failed: {e:#}"),
            }
        });
        Some(rx)
    }
    #[cfg(not(feature = "auto-update"))]
    None
}

#[cfg(feature = "auto-update")]
pub fn read_js_bundle() -> anyhow::Result<String> {
    use anyhow::Context;

    let frontend_path = crate::utils::resources_dir()?.join("bundle.js");
    let content = std::fs::read_to_string(&frontend_path).with_context(|| format!("failed to read {}", frontend_path.display()))?;
    if content.is_empty() {
        anyhow::bail!("{} is empty", frontend_path.display());
    }
    Ok(content)
}

#[cfg(feature = "auto-update")]
fn string_download(url: &str) -> anyhow::Result<String> {
    use anyhow::Context;
    use std::io::Read;

    let response = ureq::get(url).call().with_context(|| format!("GET {url} failed"))?;
    let mut buf = String::new();
    response.into_body().as_reader().read_to_string(&mut buf)?;
    Ok(buf)
}

#[cfg(feature = "auto-update")]
fn check_minor_update() -> anyhow::Result<Option<String>> {
    use anyhow::Context;

    let new_ver = string_download(constants::JS_VERSION_URL)?;
    let resource_folder = crate::utils::resources_dir()?;
    let current_ver = std::fs::read_to_string(resource_folder.join("bundle_version")).unwrap_or_else(|_| String::from("0.0.0"));

    let parsed_current_ver = semver::Version::parse(current_ver.trim()).context("can't parse current bundle version")?;
    let parsed_new_ver = semver::Version::parse(new_ver.trim()).context("can't parse remote bundle version")?;

    if parsed_new_ver > parsed_current_ver {
        let new_js = string_download(constants::JS_BUNDLE_URL)?;
        crate::utils::atomic_write(&resource_folder.join("bundle.js"), &new_js)?;
        crate::utils::atomic_write(&resource_folder.join("bundle_version"), &new_ver)?;
        Ok(Some(new_js))
    } else {
        Ok(None)
    }
}

#[cfg(feature = "auto-update")]
fn check_major_update() -> anyhow::Result<()> {
    use anyhow::Context;
    use windows::Win32::UI::Shell::ShellExecuteW;

    let buf = string_download(constants::UPDATE_URL)?;
    let json = serde_json::from_str::<serde_json::Value>(&buf).context("failed to parse update release JSON")?;
    let newest_version = json["tag_name"].as_str().context("release JSON missing tag_name")?;

    let parsed_newest = semver::Version::parse(newest_version.trim()).context("invalid release tag version")?;
    let parsed_current = semver::Version::parse(env!("CARGO_PKG_VERSION"))?;

    if parsed_newest <= parsed_current {
        return Ok(());
    }

    let download_url = json["assets"][0]["browser_download_url"]
        .as_str()
        .context("release JSON missing asset download URL")?;

    let output_path = crate::utils::exe_dir()?.join(format!("version.{}.msi", newest_version));
    let res = ureq::get(download_url).call().with_context(|| format!("failed to download {download_url}"))?;
    let mut file = std::fs::File::create(&output_path).with_context(|| format!("failed to create {}", output_path.display()))?;
    std::io::copy(&mut res.into_body().as_reader(), &mut file)?;
    drop(file);

    unsafe {
        if let IDYES = MessageBoxW(
            None,
            w!("A new version is available, update?"),
            w!("Update available"),
            MB_ICONQUESTION | MB_YESNO,
        ) {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(create_utf_string(output_path.to_string_lossy()).as_ptr()),
                w!("/q"),
                None,
                SW_NORMAL,
            );
            process::exit(0);
        }
    }
    Ok(())
}

#[cfg(feature = "packaged")]
fn installer_cleanup() -> anyhow::Result<()> {
    let exe_dir = crate::utils::exe_dir()?;

    for entry in std::fs::read_dir(&exe_dir)? {
        let entry = entry?;
        let path = entry.path();

        if path.is_file()
            && let Some(extension) = path.extension()
            && extension.eq_ignore_ascii_case("msi")
        {
            std::fs::remove_file(&path).ok();
        }
    }
    Ok(())
}

#[cfg(feature = "packaged")]
fn set_panic_hook() -> anyhow::Result<()> {
    use windows::Win32::UI::Shell::ShellExecuteW;

    let log_file_path = crate::utils::exe_dir()?.join("crash_log.txt");

    std::panic::set_hook(Box::new(move |panic_info| {
        let crash_message = format!(
            "Location: {}\n\
            Message: {}\n\
            \nStack Trace:\n{}\n",
            panic_info.location().map(|loc| loc.to_string()).unwrap_or_else(|| "Unknown".to_string()),
            panic_info
                .payload()
                .downcast_ref::<String>()
                .map(|s| s.as_str())
                .or_else(|| panic_info.payload().downcast_ref::<&str>().copied())
                .unwrap_or("<unknown>"),
            std::backtrace::Backtrace::force_capture()
        );

        std::fs::write(&log_file_path, &crash_message).ok();

        unsafe {
            let result = MessageBoxW(
                None,
                PCWSTR(
                    create_utf_string(format!(
                        "A crash report has been saved to:\n\
                     {}\n\n\
                     Click Yes to open the log.",
                        log_file_path.display()
                    ))
                    .as_ptr(),
                ),
                PCWSTR(create_utf_string("Application Error").as_ptr()),
                MB_YESNO | MB_ICONERROR,
            );

            if result == IDYES {
                ShellExecuteW(
                    None,
                    PCWSTR(create_utf_string("open").as_ptr()),
                    PCWSTR(create_utf_string(log_file_path.to_string_lossy()).as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOW,
                );
            }
        }
    }));
    Ok(())
}

pub fn register_instance() {
    unsafe {
        CreateMutexW(None, false, PCWSTR(create_utf_string(constants::INSTANCE_MUTEX).as_ptr())).ok();

        if GetLastError() == ERROR_ALREADY_EXISTS {
            eprintln!("Instance already running");
            let data = env::args().skip(1).collect::<Vec<String>>().join(" ");

            if data.is_empty() && FindWindowW(w!("krunker_webview_subwindow"), PCWSTR::null()).is_err() {
                process::exit(0);
            }
            let data_bytes = data.as_bytes();
            let copy_data = COPYDATASTRUCT {
                dwData: 0,
                cbData: data_bytes.len() as u32,
                lpData: data_bytes.as_ptr() as *mut c_void,
            };
            if let Ok(hwnd) = FindWindowExW(None, None, w!("krunker_webview"), PCWSTR::null()) {
                SendMessageW(hwnd, WM_COPYDATA, Some(WPARAM(0)), Some(LPARAM(&copy_data as *const COPYDATASTRUCT as isize)));
            } else if let Ok(hwnd) = FindWindowW(w!("krunker_webview_subwindow"), PCWSTR::null()) {
                SendMessageW(hwnd, WM_COPYDATA, None, Some(LPARAM(&copy_data as *const COPYDATASTRUCT as isize)));
            }
            process::exit(0);
        }
    }
}
