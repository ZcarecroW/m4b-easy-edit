//! What the computer is doing right now, and whether work that can wait should wait (fabula rule 9:
//! an app is a good guest). Work the user asked for and waits for never goes through here.
//!
//! | [`Work`] | waits while |
//! |---|---|
//! | `Heavy` (scan, index, thumbnails in advance) | on battery, energy saver, a full-screen app |
//! | `Light` (look for updates, refresh a feed) | energy saver, a full-screen app - and runs less often on battery ([`interval`]) |
//! | `Download` (started by the app, not by a click) | as `Light`, plus a metered connection |
//! | `Notification` (nothing urgent) | a full-screen app (game, film, presentation) |
//!
//! ```ignore
//! loop {
//!     system::until_allowed(Work::Light).await;
//!     look_for_updates().await;
//!     tokio::time::sleep(system::interval(Duration::from_secs(6 * 3600))).await;
//! }
//! ```
//!
//! Windows knows all four. macOS: Low Power Mode only. Linux: battery and the "low-power" platform
//! profile. What a system cannot tell counts as "no" - work then runs as usual.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use ts_rs::TS;

/// Energy saver, reported by an event (Windows) - the battery API does not know it on desktops.
static ENERGY_SAVER: AtomicBool = AtomicBool::new(false);

/// Sent to the interface as `app://system-state` when the power source or energy saver changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "SystemState.ts")]
pub struct SystemState {
    pub on_battery: bool,
    pub energy_saver: bool,
    /// The connection costs money or has a limit (phone hotspot, "metered connection").
    pub metered: bool,
    /// Another program fills the screen: game, film, presentation.
    pub full_screen: bool,
}

#[allow(dead_code)] // apps use what they need
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Heavy,
    Light,
    Download,
    Notification,
}

impl SystemState {
    pub fn allows(&self, work: Work) -> bool {
        match work {
            Work::Heavy => !self.on_battery && !self.energy_saver && !self.full_screen,
            Work::Light => !self.energy_saver && !self.full_screen,
            Work::Download => !self.energy_saver && !self.full_screen && !self.metered,
            Work::Notification => !self.full_screen,
        }
    }
}

/// Asks the system (well under a millisecond; nothing is polled in the background).
pub fn state() -> SystemState {
    let mut state = platform::query();
    state.energy_saver |= ENERGY_SAVER.load(SeqCst);
    state
}

/// Returns once `work` may run. Looks again every 30 s, and only while something waits: full screen
/// and metered have no usable event.
#[allow(dead_code)]
pub async fn until_allowed(work: Work) {
    while !state().allows(work) {
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}

/// Pause between two runs of recurring work: four times as long on battery.
#[allow(dead_code)]
pub fn interval(base: Duration) -> Duration {
    if platform::query().on_battery { base * 4 } else { base }
}

/// Starts listening for power changes (setup, once). The interface reacts to `app://system-state`
/// (`src/composables/useSystemState.ts`); a frozen one is not woken, it asks again on `app://resync`.
pub fn watch(app: &AppHandle) {
    let app = app.clone();
    platform::watch(move || {
        if crate::background::awake() {
            let _ = app.emit("app://system-state", state());
        }
    });
}

#[tauri::command]
pub fn system_state() -> SystemState {
    state()
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, GetSystemPowerStatus, POWERBROADCAST_SETTING,
        PowerSettingRegisterNotification, SYSTEM_POWER_STATUS,
    };
    use windows::Win32::System::SystemServices::GUID_ACDC_POWER_SOURCE;
    use windows::Win32::UI::Shell::{
        QUNS_APP, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
        SHQueryUserNotificationState,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_CALLBACK, GetForegroundWindow, GetWindowThreadProcessId,
    };
    use windows::core::GUID;

    use super::{ENERGY_SAVER, SeqCst, SystemState};

    /// Windows 11 24H2+: energy saver, also on desktops (0 off, 1 standard, 2 high). The constant is
    /// not in windows 0.62 (winnt.h GUID_ENERGY_SAVER_STATUS).
    const GUID_ENERGY_SAVER_STATUS: GUID = GUID::from_u128(0x550e8400_e29b_41d4_a716_446655440000);

    static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    pub fn query() -> SystemState {
        let mut power = SYSTEM_POWER_STATUS::default();
        // SAFETY: plain out-parameter.
        let known = unsafe { GetSystemPowerStatus(&mut power) }.is_ok();
        SystemState {
            on_battery: known && power.ACLineStatus == 0,
            energy_saver: known && power.SystemStatusFlag == 1,
            metered: metered().unwrap_or(false),
            full_screen: full_screen(),
        }
    }

    fn metered() -> windows::core::Result<bool> {
        let cost = NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?;
        let kind = cost.NetworkCostType()?;
        Ok(kind == NetworkCostType::Fixed || kind == NetworkCostType::Variable || cost.Roaming()?)
    }

    /// What Windows itself asks before it shows a notification. Our own full-screen window does not
    /// count: there the user is looking at this app.
    fn full_screen() -> bool {
        // SAFETY: no pointers but a local out-parameter.
        unsafe {
            let Ok(state) = SHQueryUserNotificationState() else { return false };
            if ![QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE, QUNS_APP].contains(&state) {
                return false;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            pid != std::process::id()
        }
    }

    pub fn watch(changed: impl Fn() + Send + Sync + 'static) {
        if CHANGED.set(Box::new(changed)).is_err() {
            return;
        }
        for guid in [GUID_ACDC_POWER_SOURCE, GUID_ENERGY_SAVER_STATUS] {
            // Registered for the life of the process, so the parameters live as long.
            let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
                Callback: Some(on_power_setting),
                Context: std::ptr::null_mut(),
            }));
            let mut handle = std::ptr::null_mut();
            // SAFETY: `params` is leaked, the callback is a plain function.
            let result = unsafe {
                PowerSettingRegisterNotification(
                    &guid,
                    DEVICE_NOTIFY_CALLBACK,
                    HANDLE(std::ptr::from_mut(params).cast()),
                    &mut handle,
                )
            };
            if result.is_err() {
                log::debug!("power setting {guid:?} not available: {result:?}");
            }
        }
    }

    /// Called by Windows on a thread pool thread, the first time right after registering.
    unsafe extern "system" fn on_power_setting(_: *const c_void, _: u32, setting: *const c_void) -> u32 {
        // SAFETY: Windows passes a POWERBROADCAST_SETTING for power setting callbacks.
        unsafe {
            let setting = setting.cast::<POWERBROADCAST_SETTING>();
            if !setting.is_null()
                && (*setting).PowerSetting == GUID_ENERGY_SAVER_STATUS
                && (*setting).DataLength >= 4
            {
                let value = std::ptr::addr_of!((*setting).Data).cast::<u32>().read_unaligned();
                ENERGY_SAVER.store(value != 0, SeqCst);
            }
        }
        if let Some(changed) = CHANGED.get() {
            changed();
        }
        0
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::SystemState;

    pub fn query() -> SystemState {
        let low_power = objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled();
        SystemState { energy_saver: low_power, ..Default::default() }
    }

    pub fn watch(_changed: impl Fn() + Send + Sync + 'static) {}
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs;

    use super::SystemState;

    pub fn query() -> SystemState {
        let read = |path: std::path::PathBuf| fs::read_to_string(path).unwrap_or_default().trim().to_string();
        let supplies: Vec<_> = fs::read_dir("/sys/class/power_supply")
            .map(|dir| dir.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        // `scope` = Device: batteries of mice and headsets
        let discharging = supplies.iter().any(|p| {
            read(p.join("type")) == "Battery"
                && read(p.join("scope")) != "Device"
                && read(p.join("status")) == "Discharging"
        });
        let plugged_in =
            supplies.iter().any(|p| read(p.join("type")) != "Battery" && read(p.join("online")) == "1");
        SystemState {
            on_battery: discharging && !plugged_in,
            energy_saver: read("/sys/firmware/acpi/platform_profile".into()) == "low-power",
            ..Default::default()
        }
    }

    pub fn watch(_changed: impl Fn() + Send + Sync + 'static) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_waits_for_the_right_things() {
        let idle = SystemState::default();
        for work in [Work::Heavy, Work::Light, Work::Download, Work::Notification] {
            assert!(idle.allows(work), "{work:?} runs on an idle, plugged-in computer");
        }
        let battery = SystemState { on_battery: true, ..idle };
        assert!(!battery.allows(Work::Heavy));
        assert!(battery.allows(Work::Light) && battery.allows(Work::Download));
        let saver = SystemState { energy_saver: true, ..idle };
        assert!(!saver.allows(Work::Heavy) && !saver.allows(Work::Light) && !saver.allows(Work::Download));
        assert!(saver.allows(Work::Notification));
        let hotspot = SystemState { metered: true, ..idle };
        assert!(!hotspot.allows(Work::Download));
        assert!(hotspot.allows(Work::Heavy) && hotspot.allows(Work::Light));
        let game = SystemState { full_screen: true, ..idle };
        for work in [Work::Heavy, Work::Light, Work::Download, Work::Notification] {
            assert!(!game.allows(work), "{work:?} leaves a full-screen program alone");
        }
    }

    #[test]
    fn asking_the_system_works_without_an_app() {
        let _ = state(); // must not panic or need COM set up by the caller
    }
}
