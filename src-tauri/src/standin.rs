//! Windows: keeps the taskbar button of a minimized window whose interface was unloaded.
//!
//! Tauri cannot drop the WebView and keep its window, and without a window the taskbar button is
//! gone. So background.rs puts this empty native window (same title, icon, place, theme; no WebView,
//! a few KB) in the taskbar before it destroys the real one. Restoring it builds the interface again;
//! the stand-in shows its empty frame at the right place until the real window covers it.
//! All functions run on the main thread (its message loop serves the window).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};

use tauri::AppHandle;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetWindowPlacement, GetWindowTextW, HICON,
    ICON_BIG, ICON_SMALL, IMAGE_ICON, IsIconic, LR_DEFAULTSIZE, LR_SHARED, LoadImageW, RegisterClassW,
    SIZE_MINIMIZED, SW_SHOWMINNOACTIVE, SendMessageW, SetWindowPlacement, WINDOW_EX_STYLE, WINDOWPLACEMENT,
    WM_CLOSE, WM_ERASEBKGND, WM_SETICON, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{BOOL, PCWSTR, w};

const CLASS: PCWSTR = w!("FabulaStandIn");
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static DARK: AtomicBool = AtomicBool::new(false);
static APP: OnceLock<AppHandle> = OnceLock::new();

/// Puts the stand-in where the minimized `real` window is. `false`: not possible, keep the real one.
pub fn open(app: &AppHandle, real: HWND, dark: bool) -> bool {
    let _ = APP.set(app.clone());
    DARK.store(dark, SeqCst);
    close();
    // SAFETY: Win32 calls on the main thread with local buffers; `real` is a live window of this
    // process, class name and window procedure are 'static.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return false };
        let instance = HINSTANCE(module.0);
        // fails harmlessly when the class exists from the last time
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(real, &mut place).is_err() {
            return false;
        }
        let mut title = [0u16; 512];
        GetWindowTextW(real, &mut title);
        title[511] = 0;
        let Ok(window) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) else {
            return false;
        };
        let on = BOOL::from(dark);
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            std::ptr::from_ref(&on).cast(),
            size_of_val(&on) as u32,
        );
        // 32512: the app icon tauri-build puts into the exe
        #[allow(clippy::manual_dangling_ptr)] // MAKEINTRESOURCE: a number, not an address
        let icon = PCWSTR(32512 as *const u16);
        for (kind, size) in [(ICON_BIG, 0), (ICON_SMALL, 16)] {
            let flags = if size == 0 { LR_SHARED | LR_DEFAULTSIZE } else { LR_SHARED };
            if let Ok(handle) = LoadImageW(Some(instance), icon, IMAGE_ICON, size, size, flags) {
                let icon = HICON(handle.0);
                SendMessageW(window, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }
        WINDOW.store(window.0 as isize, SeqCst); // before it is shown: window_proc checks it
        place.showCmd = SW_SHOWMINNOACTIVE.0 as u32;
        if SetWindowPlacement(window, &place).is_err() {
            close();
            return false;
        }
    }
    true
}

pub fn is_open() -> bool {
    WINDOW.load(SeqCst) != 0
}

pub fn close() {
    let window = WINDOW.swap(0, SeqCst);
    if window != 0 {
        // SAFETY: our own window, destroyed once (swap) on the thread that created it.
        let _ = unsafe { DestroyWindow(HWND(window as *mut _)) };
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let current = WINDOW.load(SeqCst) == window.0 as isize;
    // SAFETY: standard window procedure; the device context comes from Windows.
    unsafe {
        match message {
            // the user clicked the taskbar button
            WM_SIZE if current && wparam.0 as u32 != SIZE_MINIMIZED && !IsIconic(window).as_bool() => {
                if let Some(app) = APP.get() {
                    crate::background::show(app);
                }
                LRESULT(0)
            }
            // "Close window" in the taskbar's menu
            WM_CLOSE if current => {
                close();
                if let Some(app) = APP.get() {
                    crate::background::stand_in_closed(app);
                }
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                let mut area = RECT::default();
                let _ = GetClientRect(window, &mut area);
                let gray = if DARK.load(SeqCst) { 0x20 } else { 0xf3 }; // = Windows' own Mica base
                let brush = CreateSolidBrush(COLORREF(gray | gray << 8 | gray << 16));
                FillRect(HDC(wparam.0 as *mut _), &area, brush);
                let _ = DeleteObject(brush.into());
                LRESULT(1)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}
