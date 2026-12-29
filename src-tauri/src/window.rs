//! Creates the main window with native details per OS.
//! The window is declared in `tauri.conf.json` with `"create": false` and built here,
//! because window effects differ per platform.
//!
//! The title bar is the system's own on every OS (user decision 2026-12-27): Windows with snap
//! layouts and window menu, macOS with traffic lights, Linux as the desktop draws it. It follows the
//! app's light/dark setting (`useNativeTheme`). The backdrop stays native too: Mica (Windows 11),
//! Liquid Glass or the `Sidebar` vibrancy (macOS), none on Linux.
//!
//! The webview shows no browser UI: browser shortcuts (find bar, print, reload, browser zoom -
//! the app zooms itself, `useZoom`) and autofill suggestions are off in release builds. And it stays
//! what it is: no other page, no second window, no download, no camera/microphone/location.

use tauri::webview::{NewWindowResponse, PermissionResponse};
use tauri::{AppHandle, Url, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_window_state::StateFlags;

pub const MAIN_LABEL: &str = "main";
/// What window-state saves and restores. Not the visibility: the frontend shows the window once it
/// has rendered (no white flash). Not the decorations: a state file from an app version with its own
/// title bar would remove the native one.
pub const STATE_FLAGS: StateFlags =
    StateFlags::all().difference(StateFlags::VISIBLE).difference(StateFlags::DECORATIONS);

/// Builds the main window (hidden; the frontend shows it). Tray apps call it again whenever the
/// interface was unloaded (background.rs) - never on the main thread inside an event handler
/// (deadlocks on Windows).
pub fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_LABEL)
        .cloned()
        .expect("tauri.conf.json must declare the `main` window");

    let builder = WebviewWindowBuilder::from_config(app, &config)?
        // WebView2: F5/Ctrl+R reload, Ctrl+F find bar, Ctrl+P print, Ctrl+wheel zoom … would show
        // browser UI. Dev builds keep them (F12 devtools, reload).
        .browser_accelerator_keys(cfg!(debug_assertions))
        // WebView2 autofill drop-downs are browser UI; the app's own fields suggest values.
        .general_autofill_enabled(false)
        // The app's own page only. Links to the web open in the browser (tauri-plugin-opener).
        .on_navigation(is_app_page)
        .on_new_window(|_, _| NewWindowResponse::Deny)
        // Files are written by Rust (save dialog), never by the webview.
        .on_download(|_, _| false)
        // An app that records allows exactly that kind here (fabula-video, fabula-audio).
        .on_permission_request(|_, _| PermissionResponse::Deny);

    #[cfg(target_os = "windows")]
    let builder = {
        use tauri::utils::WindowEffect;
        use tauri::utils::config::WindowEffectsConfig;
        // Without it an empty picture of the window lies between Mica and the page. Nobody ever clears it, so
        // it stays white: behind the translucent sidebar as well, and dark mode got a light grey one.
        let builder = builder.no_redirection_bitmap(true);
        builder
            .transparent(true)
            .effects(WindowEffectsConfig { effects: vec![WindowEffect::Mica], ..Default::default() })
    };

    #[cfg(target_os = "macos")]
    let builder = {
        use tauri::utils::config::WindowEffectsConfig;
        use tauri::utils::{WindowEffect, WindowEffectState};
        builder.transparent(true).effects(WindowEffectsConfig {
            // One Liquid Glass style + one classic material: Tauri falls back to the
            // material on macOS 15 and below.
            effects: vec![WindowEffect::LiquidGlassRegular, WindowEffect::Sidebar],
            state: Some(WindowEffectState::FollowsWindowActiveState),
            ..Default::default()
        })
    };

    // Tests and photographs of the interface while somebody works at this PC: the window stays outside of the
    // screen and never takes the focus.
    let quiet =
        app.config().app.app_directories_override.is_some() && std::env::var_os("FABULA_QUIET").is_some();
    let builder = if quiet { builder.focused(false).skip_taskbar(true) } else { builder };

    let window = builder.build()?;
    if quiet {
        window.set_position(tauri::PhysicalPosition::new(-12_000, -12_000))?;
    } else {
        // window-state has restored the saved position by now; it may be unusable (monitor removed).
        keep_title_bar_reachable(&window)?;
    }
    watch_webview_crashes(&window)?;
    show_if_still_hidden(window.clone(), std::time::Duration::from_secs(3));
    Ok(window)
}

/// `tauri://localhost` (macOS, Linux), `http://tauri.localhost` (Windows), the Vite server in dev builds.
fn is_app_page(url: &Url) -> bool {
    let own = match (url.scheme(), url.host_str()) {
        ("tauri", Some("localhost")) | ("http" | "https", Some("tauri.localhost")) => true,
        ("http", Some("localhost")) => cfg!(debug_assertions) && url.port() == Some(1420),
        ("about", None) => url.path() == "blank",
        _ => false,
    };
    if !own {
        log::warn!("blocked navigation to {}://{}", url.scheme(), url.host_str().unwrap_or_default());
    }
    own
}

/// The frontend shows the window after mounting. If it fails to start (script error, broken
/// build), show the window anyway so the user sees something instead of a ghost process. Only when it
/// was never visible: a window the user closes to the tray right after opening must stay there.
fn show_if_still_hidden(window: WebviewWindow, after: std::time::Duration) {
    std::thread::spawn(move || {
        let step = std::time::Duration::from_millis(50);
        for _ in 0..after.as_millis() / step.as_millis() {
            if window.is_visible().unwrap_or(true) {
                return;
            }
            std::thread::sleep(step);
        }
        log::warn!("frontend did not show the window within {after:?}; showing it now");
        let _ = window.show();
    });
}

/// window-state (and any saved position) restores a window wherever it touches a monitor - also
/// with only a few pixels on screen or with the title bar above the top edge (monitor unplugged,
/// resolution or scaling changed). Centre it when the title bar is not on a monitor's work area.
pub fn keep_title_bar_reachable(window: &WebviewWindow) -> tauri::Result<()> {
    if window.is_maximized()? || window.is_fullscreen()? {
        return Ok(());
    }
    let pos = window.outer_position()?;
    let size = window.outer_size()?;
    let scale = window.scale_factor()?;
    // the strip a user can grab: the top 32 logical px, at least 120 logical px of it visible
    let (strip_h, min_w) = ((32.0 * scale) as i32, (120.0 * scale) as i32);
    let (left, top, right) = (pos.x, pos.y, pos.x + size.width as i32);
    let reachable = window.available_monitors()?.iter().any(|m| {
        let wa = m.work_area();
        let (wl, wt) = (wa.position.x, wa.position.y);
        let (wr, wb) = (wl + wa.size.width as i32, wt + wa.size.height as i32);
        let visible_w = right.min(wr) - left.max(wl);
        // top edge inside the work area (the invisible resize border may stick out a few px)
        visible_w >= min_w && top >= wt - (8.0 * scale) as i32 && top + strip_h <= wb
    });
    if !reachable {
        log::warn!("window at {pos:?} ({size:?}) has no reachable title bar; centring it");
        window.center()?;
    }
    Ok(())
}

/// WebView2 only: when the renderer process dies or hangs (out of memory, GPU reset, killed),
/// WebView2 shows its "This page is having a problem" page and nothing tells the app - Tauri
/// exposes no event for it. Listen to `ProcessFailed` (Microsoft Learn: "Handling process-related
/// events in WebView2") through the raw controller and reload the page for renderer failures.
#[cfg(windows)]
fn watch_webview_crashes(window: &WebviewWindow) -> tauri::Result<()> {
    let target = window.clone();
    window.with_webview(move |webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
        };
        use webview2_com::ProcessFailedEventHandler;
        let core = match unsafe { webview.controller().CoreWebView2() } {
            Ok(core) => core,
            Err(e) => return log::warn!("no CoreWebView2 for the crash watcher: {e}"),
        };
        let handler = ProcessFailedEventHandler::create(Box::new(move |_sender, args| {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            if let Some(args) = args {
                unsafe { args.ProcessFailedKind(&mut kind)? };
            }
            log::error!("WebView2 process failed (COREWEBVIEW2_PROCESS_FAILED_KIND {})", kind.0);
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
            {
                // not from inside the COM callback (WebView2 reentrancy rules)
                let window = target.clone();
                std::thread::spawn(move || {
                    let _ = window.reload();
                });
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = unsafe { core.add_ProcessFailed(&handler, &mut token) } {
            log::warn!("could not watch WebView2 crashes: {e}");
        }
    })
}

#[cfg(not(windows))]
fn watch_webview_crashes(_window: &WebviewWindow) -> tauri::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_page_opens() {
        let opens = |url: &str| is_app_page(&Url::parse(url).unwrap());
        assert!(opens("tauri://localhost/index.html#/settings"));
        assert!(opens("http://tauri.localhost/"));
        for foreign in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "http://localhost:8080/",
            "file:///C:/Windows/win.ini",
            "data:text/html,hi",
        ] {
            assert!(!opens(foreign), "{foreign}");
        }
    }
}
