//! How much of the computer this app takes (fabula rules 9 and 10).
//!
//! - **Nobody looks** (tray, unloaded): background.rs switches the process to Windows' efficiency
//!   mode - slow, economical CPU cores, idle priority - and gives unused memory back once.
//! - **Work the user started goes on without the window** (upload, export): hold a [`FullSpeed`].
//! - **Long calculations** (convert, index): [`run_batch`], or [`lower_thread_priority`] as the
//!   `start_handler` of a rayon pool with [`worker_threads`] threads. The computer stays usable;
//!   they only take what others leave.
//!
//! Child processes inherit the idle priority class: [`set_economical`]`(false)` before starting
//! WebView2 or a sidecar that has to be fast (background.rs does it for the interface).

use std::sync::Mutex;

#[derive(Default)]
struct Mode {
    wanted: bool,
    holds: usize,
    active: bool,
}

static MODE: Mutex<Mode> = Mutex::new(Mode { wanted: false, holds: 0, active: false });

fn change(f: impl FnOnce(&mut Mode)) {
    let mut mode = MODE.lock().expect("efficiency mode");
    f(&mut mode);
    let active = mode.wanted && mode.holds == 0;
    if active != mode.active {
        mode.active = active;
        platform::set_process_economical(active);
        log::debug!("efficiency mode: {active}");
    }
}

/// Economical while nobody looks at the app; full speed otherwise.
pub fn set_economical(on: bool) {
    change(|mode| mode.wanted = on);
}

/// Sets efficiency mode once more, a while after the window left the foreground. Tools like Process
/// Lasso raise the priority of the foreground program and restore the old one seconds after it lost
/// the focus - over ours. Once is enough; the app does not fight the user's tool in a loop.
pub fn reapply() {
    let mode = MODE.lock().expect("efficiency mode");
    if mode.active {
        platform::set_process_economical(true);
    }
}

/// Keeps the app at full speed while it lives, also in the tray: work the user started and waits for.
#[allow(dead_code)]
pub struct FullSpeed(());

#[allow(dead_code)]
impl FullSpeed {
    pub fn hold() -> Self {
        change(|mode| mode.holds += 1);
        Self(())
    }
}

impl Drop for FullSpeed {
    fn drop(&mut self) {
        change(|mode| mode.holds -= 1);
    }
}

/// Gives memory the app no longer needs back to the system. Once, after the interface was unloaded -
/// never regularly: what is still used has to be fetched again.
pub fn release_memory() {
    platform::release_memory();
}

/// Threads for long calculations: one CPU stays free, on battery half of them.
#[allow(dead_code)]
pub fn worker_threads() -> usize {
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let share = if crate::system::state().on_battery { cpus / 2 } else { cpus - 1 };
    share.max(1)
}

/// The current thread steps back behind everything the user is doing. For threads of your own only,
/// never for threads of tokio or Tauri (they are reused).
#[allow(dead_code)]
pub fn lower_thread_priority() {
    platform::lower_thread_priority();
}

/// Runs one long calculation on a thread of its own with low priority.
#[allow(dead_code)]
pub async fn run_batch<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> std::io::Result<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new().name("batch".into()).spawn(move || {
        lower_thread_priority();
        let _ = tx.send(job());
    })?;
    rx.await.map_err(|_| std::io::Error::other("the calculation ended without a result"))
}

#[cfg(windows)]
mod platform {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
        ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, SetProcessWorkingSetSize,
        SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
    };

    /// Microsoft Learn, "Quality of Service": EcoQoS plus idle priority = efficiency mode, the green
    /// leaf in Task Manager. Off hands the decision back to Windows (`ControlMask` 0).
    pub fn set_process_economical(on: bool) {
        let mask =
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if on { mask } else { 0 },
            StateMask: if on { mask } else { 0 },
        };
        // SAFETY: pseudo handle of this process, a local struct with its size.
        let result = unsafe {
            SetProcessInformation(
                GetCurrentProcess(),
                ProcessPowerThrottling,
                std::ptr::from_ref(&state).cast(),
                size_of_val(&state) as u32,
            )
            .and_then(|()| {
                SetPriorityClass(
                    GetCurrentProcess(),
                    if on { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS },
                )
            })
        };
        if let Err(e) = result {
            log::warn!("efficiency mode {on}: {e}");
        }
    }

    pub fn release_memory() {
        // SAFETY: (-1, -1) is the documented "trim the working set" request for the own process.
        let _ = unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
    }

    pub fn lower_thread_priority() {
        // SAFETY: pseudo handle of the calling thread.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
    }
}

/// macOS puts hidden apps to sleep by itself (App Nap); Linux lets a normal process lower its
/// priority but not raise it again - so only batch threads change there.
#[cfg(unix)]
mod platform {
    pub fn set_process_economical(_on: bool) {}

    pub fn release_memory() {}

    #[cfg(target_os = "macos")]
    pub fn lower_thread_priority() {
        // SAFETY: changes the calling thread only.
        unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
    }

    #[cfg(target_os = "linux")]
    pub fn lower_thread_priority() {
        // SAFETY: id 0 = the calling thread (Linux keeps nice values per thread).
        unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_in_progress_keeps_full_speed() {
        let active = || MODE.lock().unwrap().active;
        set_economical(true);
        assert!(active());
        let upload = FullSpeed::hold();
        assert!(!active(), "an upload in the tray is not slowed down");
        drop(upload);
        assert!(active(), "economical again when the work is done");
        set_economical(false);
        assert!(!active());
    }

    #[test]
    fn leaves_the_user_a_cpu() {
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        assert!(worker_threads() >= 1 && (cpus == 1 || worker_threads() < cpus));
    }

    #[test]
    fn batch_returns_its_result() {
        let sum = tauri::async_runtime::block_on(run_batch(|| (1..=10u32).sum::<u32>()));
        assert_eq!(sum.unwrap(), 55);
    }
}
