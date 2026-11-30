use crate::constants;
use anyhow::Context;
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::{
        LazyLock, Mutex,
        mpsc::{Sender, channel},
    },
    thread, time,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{Foundation::*, UI::WindowsAndMessaging::PostMessageW},
    core::*,
};

static LAST_CONNECTED_LOBBY: LazyLock<Mutex<IpAddr>> = LazyLock::new(|| Mutex::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));

static PING_SENDER: LazyLock<Sender<isize>> = LazyLock::new(|| {
    let (tx, rx) = channel::<isize>();
    thread::spawn(move || {
        while let Ok(raw_hwnd) = rx.recv() {
            let addr = *LAST_CONNECTED_LOBBY.lock().unwrap();
            if let Ok(reply) = ping_rs::send_ping(
                &addr,
                time::Duration::from_secs(1),
                Default::default(),
                Some(&ping_rs::PingOptions { ttl: 128, dont_fragment: true }),
            ) {
                unsafe {
                    let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), constants::WM_PING_RESULT, WPARAM(reply.rtt as usize), LPARAM(0));
                }
            }
        }
    });
    tx
});

fn lookup_first_ip(host: &str) -> anyhow::Result<IpAddr> {
    dns_lookup::lookup_host(host)?.next().with_context(|| format!("no addresses resolved for {host}"))
}

fn resolve_lobby_host(params: &str) -> anyhow::Result<()> {
    let json = serde_json::from_str::<serde_json::Value>(params).context("failed to parse DevTools event JSON")?;
    let Some(url) = json["url"].as_str() else {
        return Ok(());
    };
    if !url.contains("lobby-") {
        return Ok(());
    }
    let Some(host) = url
        .split("://")
        .nth(1)
        .and_then(|s| s.split('/').next())
        .and_then(|s| s.split(':').next())
        .filter(|h| !h.is_empty())
        .map(str::to_string)
    else {
        return Ok(());
    };

    thread::spawn(move || match lookup_first_ip(&host) {
        Ok(ip) => *LAST_CONNECTED_LOBBY.lock().unwrap() = ip,
        Err(e) => eprintln!("failed to resolve lobby host {host}: {e:#}"),
    });
    Ok(())
}

pub fn load(window: &ICoreWebView2) -> anyhow::Result<()> {
    unsafe {
        window.CallDevToolsProtocolMethod(w!("Network.enable"), w!("{}"), None)?;

        let ws_receiver = window.GetDevToolsProtocolEventReceiver(w!("Network.webSocketCreated"))?;

        let handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut params = PWSTR::null();
            args.ParameterObjectAsJson(&mut params)?;
            let params = take_pwstr(params);
            if let Err(e) = resolve_lobby_host(&params) {
                eprintln!("ping websocket handler error: {e:#}");
            }
            Ok(())
        }));

        let mut token = 0i64;
        ws_receiver.add_DevToolsProtocolEventReceived(&handler, &mut token)?;
    }
    Ok(())
}

pub fn ping(hwnd: HWND) -> anyhow::Result<()> {
    PING_SENDER.send(hwnd.0 as isize).context("ping worker channel closed")?;
    Ok(())
}
