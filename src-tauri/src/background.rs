//! The interface is disposable: nobody looks at it, so it costs (almost) nothing. Measured
//! 2026-12-07 (Windows 11, WebView2 158): the interface takes ~210-225 MB in six WebView2 processes,
//! the Rust core ~5-11 MB.
//!
//! | Window | Interface | App process |
//! |---|---|---|
//! | shown | running | full speed |
//! | minimized | frozen: invisible, suspended, memory target "low"; restoring is instant | full speed |
//! | minimized for [`Unload::Minimized`] (10 min) | **destroyed**; Windows: a stand-in keeps the taskbar button (standin.rs), macOS: the Dock icon opens it again, Linux: stays frozen | efficiency mode |
//! | in the tray (feature `tray`: close button) | frozen at once, **destroyed** after [`Unload::Hidden`] (1 min) | efficiency mode |
//! | started with `--autostart` / `--background` (feature `tray`) | never created until opened | efficiency mode |
//!
//! The frontend holds it ([`UiHold`], `useUiHold`): `loaded` = unsaved input or a running job, freeze
//! but do not unload; `running` = it plays or records, do not even freeze.
//!
//! Opening rebuilds it ([`show`]); `src/lib/background.ts` restores the last view from [`ui_session`].
//! Events the frontend must not miss go through [`deliver`] (queued until `ui_ready`). Live data an
//! app pushes should check [`awake`] - events into a suspended WebView2 wake its renderer - and the
//! frontend re-reads its state on `app://resync`. Polling in Rust can slow down via [`on_active`].
//! Heavy work of an autostarted app waits for [`settled`]. Windows shutdown guards need their own
//! hidden window (fabula-tauri background-apps.md): the main window may not exist.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WindowEvent};
use ts_rs::TS;

use crate::efficiency;
use crate::window::MAIN_LABEL;

static GENERATION: AtomicU64 = AtomicU64::new(0);
static CREATING: AtomicBool = AtomicBool::new(false);
static UNLOADING: AtomicBool = AtomicBool::new(false);
static UNLOADED: AtomicBool = AtomicBool::new(false);
static FROZEN: AtomicBool = AtomicBool::new(false);
static HOLD: AtomicU8 = AtomicU8::new(UiHold::None as u8);
static READY: AtomicBool = AtomicBool::new(false);
static QUITTING: AtomicBool = AtomicBool::new(false);
static AUTOSTARTED: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicBool = AtomicBool::new(false);
static OPENED_NOW: tokio::sync::Notify = tokio::sync::Notify::const_new();
static QUEUE: Mutex<Vec<UiEvent>> = Mutex::new(Vec::new());
static SESSION: Mutex<Option<String>> = Mutex::new(None);
type ActiveListener = Box<dyn Fn(&AppHandle, bool) + Send + Sync>;
static ACTIVE_LISTENER: OnceLock<ActiveListener> = OnceLock::new();

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, export_to = "UiEvent.ts")]
pub struct UiEvent {
    pub event: String,
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

/// What the interface needs while nobody looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "UiHold.ts")]
#[repr(u8)]
pub enum UiHold {
    /// Nothing: freeze and unload.
    None,
    /// Unsaved input, a job whose progress it shows: freeze, do not unload.
    Loaded,
    /// It plays, records or calculates itself: leave it alone.
    Running,
}

/// How long the interface stays frozen before it is destroyed.
#[derive(Clone, Copy, PartialEq)]
enum Unload {
    #[cfg_attr(not(feature = "tray"), allow(dead_code))]
    Hidden,
    Minimized,
}

impl Unload {
    fn after(self) -> Duration {
        match self {
            Self::Hidden => seconds("FABULA_UI_UNLOAD_SECS", 60),
            Self::Minimized => seconds("FABULA_UI_UNLOAD_MINIMIZED_SECS", 600),
        }
    }

    fn still_applies(self, window: &WebviewWindow) -> bool {
        match self {
            Self::Hidden => !window.is_visible().unwrap_or(true),
            Self::Minimized => window.is_minimized().unwrap_or(false),
        }
    }
}

/// A duration tests can shorten with an environment variable.
fn seconds(variable: &str, default: u64) -> Duration {
    Duration::from_secs(std::env::var(variable).ok().and_then(|s| s.parse().ok()).unwrap_or(default))
}

/// Called with `true` when someone looks at the interface, `false` when it is frozen or gone.
#[allow(dead_code)] // for apps with background polling
pub fn on_active(listener: impl Fn(&AppHandle, bool) + Send + Sync + 'static) {
    let _ = ACTIVE_LISTENER.set(Box::new(listener));
}

/// The interface exists, listens and is not frozen: live data may be sent.
pub fn awake() -> bool {
    READY.load(SeqCst) && !FROZEN.load(SeqCst)
}

fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(MAIN_LABEL)
}

fn set_active(app: &AppHandle, active: bool) {
    if let Some(listener) = ACTIVE_LISTENER.get() {
        listener(app, active);
    }
}

fn hold() -> u8 {
    HOLD.load(SeqCst)
}

/// Started by the system at login: heavy work waits ([`settled`]), the app is economical from the
/// first moment.
#[cfg_attr(not(feature = "tray"), allow(dead_code))]
pub fn started_hidden(args: &[String]) {
    AUTOSTARTED.store(args.iter().any(|a| a == "--autostart"), SeqCst);
    efficiency::set_economical(true);
}

/// Returns when heavy work may begin: at once after a normal start; after a start at login 45 s
/// later (signing in stays fast), or as soon as the user opens the window.
#[allow(dead_code)] // for apps with work of their own
pub async fn settled() {
    static STARTED: OnceLock<tokio::time::Instant> = OnceLock::new();
    let started = *STARTED.get_or_init(tokio::time::Instant::now);
    let opened = OPENED_NOW.notified();
    tokio::pin!(opened);
    opened.as_mut().enable(); // from here on no opening is missed
    if !AUTOSTARTED.load(SeqCst) || OPENED.load(SeqCst) {
        return;
    }
    tokio::select! {
        () = tokio::time::sleep_until(started + seconds("FABULA_SETTLE_SECS", 45)) => {}
        () = opened => {}
    }
}

/// Ends the app (tray menu; Windows: "Close window" of the stand-in).
#[cfg_attr(not(any(windows, feature = "tray")), allow(dead_code))]
pub fn quit(app: &AppHandle) {
    QUITTING.store(true, SeqCst);
    app.exit(0);
}

pub fn quitting() -> bool {
    QUITTING.load(SeqCst)
}

/// The last window is gone, but the app goes on (`RunEvent::ExitRequested` without a code).
pub fn stays_without_window() -> bool {
    !quitting() && (cfg!(feature = "tray") || UNLOADED.load(SeqCst))
}

/// Opens the window - creates the interface again when it was unloaded or never built.
pub fn show(app: &AppHandle) {
    GENERATION.fetch_add(1, SeqCst); // cancels a scheduled unload
    efficiency::set_economical(false); // first: WebView2's processes inherit the priority
    OPENED.store(true, SeqCst);
    OPENED_NOW.notify_waiters();
    if UNLOADING.load(SeqCst) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            for _ in 0..40 {
                if main_window(&app).is_none() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            create(&app);
        });
        return;
    }
    match main_window(app) {
        Some(w) => {
            thaw(&w);
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
            set_active(app, true);
        }
        None => create(app),
    }
}

fn create(app: &AppHandle) {
    if CREATING.swap(true, SeqCst) {
        return;
    }
    let app = app.clone();
    // Not on the main thread: WebviewWindowBuilder::build() deadlocks inside event handlers on Windows.
    tauri::async_runtime::spawn(async move {
        let result = crate::window::create_main_window(&app); // the frontend shows it once rendered
        CREATING.store(false, SeqCst);
        match result {
            Ok(window) => {
                UNLOADED.store(false, SeqCst);
                set_active(&app, true);
                replace_stand_in(&app, &window).await;
            }
            Err(e) => log::error!("could not create the window: {e}"),
        }
    });
}

/// The real window is on screen: the stand-in behind it goes.
#[cfg(windows)]
async fn replace_stand_in(app: &AppHandle, window: &WebviewWindow) {
    if !crate::standin::is_open() {
        return;
    }
    for _ in 0..250 {
        if window.is_visible().unwrap_or(true) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = window.set_focus();
    let _ = app.run_on_main_thread(crate::standin::close);
}

#[cfg(not(windows))]
async fn replace_stand_in(_app: &AppHandle, _window: &WebviewWindow) {}

/// The user closed the unloaded, minimized window from the taskbar.
#[cfg(windows)]
pub fn stand_in_closed(app: &AppHandle) {
    if cfg!(not(feature = "tray")) {
        quit(app);
    }
}

fn schedule_unload(app: &AppHandle, unload: Unload) {
    // Linux: no way to keep the taskbar entry of a minimized window - it stays loaded
    if unload == Unload::Minimized && cfg!(target_os = "linux") {
        return;
    }
    let generation = GENERATION.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(unload.after()).await;
        if GENERATION.load(SeqCst) != generation || hold() > UiHold::None as u8 || quitting() {
            return;
        }
        let Some(w) = main_window(&app) else { return };
        if !unload.still_applies(&w) {
            return;
        }
        #[cfg(windows)]
        if unload == Unload::Minimized && !open_stand_in(&app, &w).await {
            return; // stays frozen
        }
        save_window_state(&app).await;
        UNLOADING.store(true, SeqCst);
        UNLOADED.store(true, SeqCst);
        READY.store(false, SeqCst);
        if let Err(e) = w.destroy() {
            UNLOADING.store(false, SeqCst);
            UNLOADED.store(false, SeqCst);
            return log::warn!("could not unload the interface: {e}");
        }
        log::info!("interface unloaded");
        efficiency::set_economical(true);
        efficiency::reapply();
        tokio::time::sleep(Duration::from_secs(3)).await; // WebView2 has ended
        if UNLOADED.load(SeqCst) {
            efficiency::release_memory();
        }
    });
}

/// On the main thread only: the plugin holds its lock while it asks the window for its size, and the events of
/// the window want the same lock. Called from another thread, both wait for each other for ever - the app hung
/// while it was minimized (2026-12-27).
async fn save_window_state(app: &AppHandle) {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        use tauri_plugin_window_state::AppHandleExt;
        if let Err(e) = handle.save_window_state(crate::window::STATE_FLAGS) {
            log::warn!("window state: {e}");
        }
        let _ = tx.send(());
    });
    let _ = rx.await;
}

#[cfg(windows)]
async fn open_stand_in(app: &AppHandle, window: &WebviewWindow) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (handle, window) = (app.clone(), window.clone());
    let _ = app.run_on_main_thread(move || {
        let dark = matches!(window.theme(), Ok(tauri::Theme::Dark));
        let _ = tx.send(window.hwnd().is_ok_and(|real| crate::standin::open(&handle, real, dark)));
    });
    rx.await.unwrap_or(false)
}

/// The frontend changed what it needs. Less than before while nobody looks: catch up.
pub fn set_hold(app: &AppHandle, level: UiHold) {
    if HOLD.swap(level as u8, SeqCst) <= level as u8 {
        return;
    }
    let Some(w) = main_window(app) else { return };
    let unload = if w.is_minimized().unwrap_or(false) {
        Unload::Minimized
    } else if !w.is_visible().unwrap_or(true) {
        Unload::Hidden
    } else {
        return;
    };
    freeze(&w);
    schedule_unload(app, unload);
}

/// An event the interface must not miss: emitted when it listens, otherwise queued for `ui_ready`
/// (open the window first with [`show`]).
#[allow(dead_code)] // for tray actions that need a question in the window
pub fn deliver(app: &AppHandle, event: &str, payload: serde_json::Value) {
    if READY.load(SeqCst) {
        let _ = app.emit(event, payload);
    } else {
        QUEUE.lock().expect("ui queue").push(UiEvent { event: event.to_string(), payload });
    }
}

/// Window events of the main window: minimize freezes, restore thaws; tray apps: close = tray.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != MAIN_LABEL {
        return;
    }
    let app = window.app_handle();
    match event {
        #[cfg(feature = "tray")]
        WindowEvent::CloseRequested { api, .. } if !quitting() => {
            api.prevent_close();
            tray::hide(app);
        }
        WindowEvent::Resized(_) => {
            let minimized = window.is_minimized().unwrap_or(false);
            let frozen = FROZEN.load(SeqCst);
            let Some(w) = main_window(app) else { return };
            if minimized && !frozen {
                freeze(&w);
                set_active(app, false);
                schedule_unload(app, Unload::Minimized);
            } else if !minimized && window.is_visible().unwrap_or(false) {
                wake(app, &w);
            }
        }
        // safety net: a visible window never stays frozen (blank page)
        WindowEvent::Focused(true) => {
            if let Some(w) = main_window(app) {
                wake(app, &w);
            }
        }
        WindowEvent::Destroyed => {
            READY.store(false, SeqCst);
            FROZEN.store(false, SeqCst);
            UNLOADING.store(false, SeqCst);
            HOLD.store(UiHold::None as u8, SeqCst); // what held it is gone
            set_active(app, false);
        }
        _ => {}
    }
}

fn wake(app: &AppHandle, w: &WebviewWindow) {
    if FROZEN.load(SeqCst) {
        GENERATION.fetch_add(1, SeqCst);
        thaw(w);
        set_active(app, true);
    }
}

/// WebView2: invisible (no painting, throttled timers), memory target "low", suspended.
/// Microsoft Learn: ICoreWebView2_3::TrySuspend, ICoreWebView2_19::MemoryUsageTargetLevel.
#[cfg(windows)]
fn freeze(w: &WebviewWindow) {
    if hold() >= UiHold::Running as u8 || FROZEN.swap(true, SeqCst) {
        return;
    }
    let _ = w.with_webview(|webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, ICoreWebView2_3, ICoreWebView2_19,
        };
        use webview2_com::TrySuspendCompletedHandler;
        use windows::core::Interface;
        let controller = webview.controller();
        // SAFETY: COM calls on the UI thread (with_webview runs there) on live WebView2 objects.
        unsafe {
            if let Err(e) = controller.SetIsVisible(false) {
                return log::warn!("freeze: SetIsVisible: {e}");
            }
            let Ok(core) = controller.CoreWebView2() else { return };
            if let Ok(core) = core.cast::<ICoreWebView2_19>() {
                let _ = core.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
            if let Ok(core) = core.cast::<ICoreWebView2_3>() {
                let handler = TrySuspendCompletedHandler::create(Box::new(|result, suspended| {
                    log::debug!("WebView2 suspended: {suspended} ({result:?})");
                    Ok(())
                }));
                let _ = core.TrySuspend(&handler);
            }
        }
    });
}

#[cfg(windows)]
fn thaw(w: &WebviewWindow) {
    if !FROZEN.swap(false, SeqCst) {
        return;
    }
    let _ = w.with_webview(|webview| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_19,
        };
        use windows::core::Interface;
        let controller = webview.controller();
        // SAFETY: see freeze().
        unsafe {
            if let Ok(core) = controller.CoreWebView2()
                && let Ok(core) = core.cast::<ICoreWebView2_19>()
            {
                let _ = core.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
            }
            // visible again = resumed
            if let Err(e) = controller.SetIsVisible(true) {
                log::warn!("thaw: SetIsVisible: {e}");
            }
        }
    });
    let _ = w.emit("app://resync", ());
}

// macOS/Linux: WKWebView/WebKitGTK throttle hidden pages themselves; unloading still applies.
#[cfg(not(windows))]
fn freeze(_w: &WebviewWindow) {
    if hold() < UiHold::Running as u8 {
        FROZEN.store(true, SeqCst);
    }
}

#[cfg(not(windows))]
fn thaw(w: &WebviewWindow) {
    if FROZEN.swap(false, SeqCst) {
        let _ = w.emit("app://resync", ());
    }
}

// ---------------------------------------------------------------- tray

/// Apps that go on working without a window (cargo feature `tray`, `new-app.mjs --tray`).
#[cfg(feature = "tray")]
pub mod tray {
    use tauri::AppHandle;
    use tauri::menu::{MenuBuilder, MenuItemBuilder};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    use super::{Unload, efficiency, freeze, main_window, quit, schedule_unload, set_active, show};

    /// Started with Windows (`--autostart`, tauri-plugin-autostart args) or by a CLI/script (`--background`).
    pub fn wants_hidden(args: &[String]) -> bool {
        args.iter().any(|a| a == "--autostart" || a == "--background")
    }

    /// Tray icon: left click opens, menu Open / Quit. Rebuild the menu for live state (debounced, on
    /// the main thread - fabula-tauri background-apps.md).
    pub fn create(app: &AppHandle) -> tauri::Result<()> {
        let german = tauri_plugin_os::locale().is_some_and(|l| l.to_ascii_lowercase().starts_with("de"));
        let menu = MenuBuilder::new(app)
            .item(&MenuItemBuilder::with_id("show", if german { "Öffnen" } else { "Open" }).build(app)?)
            .separator()
            .item(&MenuItemBuilder::with_id("quit", if german { "Beenden" } else { "Quit" }).build(app)?)
            .build()?;
        let mut builder = TrayIconBuilder::with_id("main")
            .tooltip(app.package_info().name.clone())
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().as_ref() {
                "show" => show(app),
                "quit" => quit(app),
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    show(tray.app_handle());
                }
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;
        Ok(())
    }

    /// Window into the tray: hide + freeze now, destroy after a minute.
    pub fn hide(app: &AppHandle) {
        let Some(w) = main_window(app) else { return };
        let _ = w.hide();
        freeze(&w);
        set_active(app, false);
        efficiency::set_economical(true);
        schedule_unload(app, Unload::Hidden);
    }
}

// ---------------------------------------------------------------- commands

/// The interface has registered its listeners: returns the events queued while none listened.
#[tauri::command]
pub fn ui_ready() -> Vec<UiEvent> {
    READY.store(true, SeqCst);
    std::mem::take(&mut *QUEUE.lock().expect("ui queue"))
}

/// The last view (JSON from `src/lib/background.ts`) - restored when the interface is built again.
#[tauri::command]
pub fn ui_session() -> Option<String> {
    SESSION.lock().expect("ui session").clone()
}

#[tauri::command]
pub fn set_ui_session(value: String) {
    if value.len() <= 4096 {
        *SESSION.lock().expect("ui session") = Some(value);
    }
}

#[tauri::command]
pub fn set_ui_hold(app: AppHandle, hold: UiHold) {
    set_hold(&app, hold);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_start_does_not_wait() {
        let quick = tauri::async_runtime::block_on(async {
            tokio::time::timeout(Duration::from_secs(1), settled()).await
        });
        assert!(quick.is_ok());
    }

    #[test]
    fn holds_are_ordered() {
        assert!(UiHold::Running > UiHold::Loaded && UiHold::Loaded > UiHold::None);
    }
}
