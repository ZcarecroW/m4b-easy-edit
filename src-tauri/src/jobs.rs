//! Long work the user waits for: it can be cancelled, runs at full speed also when the window is minimized, and the
//! computer does not fall asleep over it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::efficiency::{self, FullSpeed};
use crate::error::AppResult;
use crate::library::lock;
use crate::saving::Means;

#[derive(Default)]
pub struct Jobs {
    running: Mutex<HashMap<u32, Arc<AtomicBool>>>,
}

impl Jobs {
    pub fn cancel(&self, job: u32) {
        if let Some(flag) = lock(&self.running).get(&job) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn busy(&self) -> bool {
        !lock(&self.running).is_empty()
    }

    /// The program ends: gives running jobs a moment to remove their unfinished files.
    pub fn end_all(&self) {
        for flag in lock(&self.running).values() {
            flag.store(true, Ordering::Relaxed);
        }
        let begin = Instant::now();
        while self.busy() && begin.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Runs `work` on a thread of its own under this number (chosen by the interface).
    pub async fn run<T: Send + 'static>(
        &self,
        job: u32,
        work: impl FnOnce(&Means) -> AppResult<T> + Send + 'static,
    ) -> AppResult<T> {
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&self.running).insert(job, cancel.clone());
        let _full_speed = FullSpeed::hold();
        let result = efficiency::run_batch(move || {
            let _awake = Awake::keep();
            work(&Means {
                threads: efficiency::worker_threads(),
                on_thread: &efficiency::lower_thread_priority,
                cancel: &cancel,
            })
        })
        .await;
        lock(&self.running).remove(&job);
        result?
    }
}

/// Keeps the computer awake (the display may turn off) as long as this thread holds it.
struct Awake;

impl Awake {
    #[cfg(windows)]
    fn keep() -> Self {
        use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        // SAFETY: only sets a state of the calling thread.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self
    }

    #[cfg(not(windows))]
    fn keep() -> Self {
        Self
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        #[cfg(windows)]
        {
            use windows::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            // SAFETY: as above, back to normal.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppErrorKind;

    #[test]
    fn jobs_can_be_cancelled_and_leave_the_list() {
        let jobs = Arc::new(Jobs::default());
        let other = jobs.clone();
        let result = tauri::async_runtime::block_on(jobs.run(7, move |means| {
            assert!(other.busy());
            other.cancel(8);
            assert!(!means.cancel.load(Ordering::Relaxed));
            other.cancel(7);
            if means.cancel.load(Ordering::Relaxed) { Err(m4b::Error::Cancelled.into()) } else { Ok(()) }
        }));
        assert_eq!(result.unwrap_err().kind(), AppErrorKind::Cancelled);
        assert!(!jobs.busy());
        jobs.end_all();
    }
}
