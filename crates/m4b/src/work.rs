//! Many parts, several threads, results in order.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use crate::error::{Error, Result};

/// How a long calculation runs, and how to follow and stop it.
pub struct Control<'a> {
    pub threads: usize,
    /// Called at the start of every thread: the app lowers its priority there.
    pub on_thread: &'a (dyn Fn() + Sync),
    /// From 0 to 1.
    pub progress: &'a (dyn Fn(f32) + Sync),
    pub cancel: &'a AtomicBool,
}

impl Control<'_> {
    pub fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
    }
}

/// Runs `work` for each of the `parts` with a tool of its own per thread, and gives the results to `take` in order.
pub fn in_order<Tool, Output: Send>(
    parts: usize,
    control: &Control,
    tool: impl Fn() -> Result<Tool> + Sync,
    work: impl Fn(&mut Tool, usize) -> Result<Output> + Sync,
    mut take: impl FnMut(Output) -> Result<()>,
) -> Result<()> {
    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel();
        for _ in 0..control.threads.clamp(1, parts.max(1)) {
            let sender = sender.clone();
            let (next, stop, tool, work) = (&next, &stop, &tool, &work);
            scope.spawn(move || {
                (control.on_thread)();
                let mut own = None;
                while !stop.load(Ordering::Relaxed) {
                    let part = next.fetch_add(1, Ordering::Relaxed);
                    if part >= parts {
                        break;
                    }
                    // Damaged data can make a decoder panic: that ends this job, not the program.
                    let result = catch_unwind(AssertUnwindSafe(|| {
                        control.check()?;
                        if own.is_none() {
                            own = Some(tool()?);
                        }
                        work(own.as_mut().expect("just made"), part)
                    }))
                    .unwrap_or_else(|_| Err(Error::damaged("the sound could not be worked on")));
                    if sender.send((part, result)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);

        let mut waiting = BTreeMap::new();
        let mut due = 0;
        let mut finish = || -> Result<()> {
            for (part, result) in &receiver {
                waiting.insert(part, result?);
                while let Some(output) = waiting.remove(&due) {
                    take(output)?;
                    due += 1;
                }
            }
            Ok(())
        };
        let result = finish();
        stop.store(true, Ordering::Relaxed);
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(cancel: &AtomicBool) -> Control<'_> {
        Control { threads: 4, on_thread: &|| {}, progress: &|_| {}, cancel }
    }

    #[test]
    fn results_arrive_in_order() {
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        let slow_start = |_: &mut (), part: usize| {
            std::thread::sleep(std::time::Duration::from_millis(if part % 4 == 0 { 8 } else { 1 }));
            Ok(part)
        };
        in_order(
            40,
            &control(&cancel),
            || Ok(()),
            slow_start,
            |part| {
                seen.push(part);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(seen, (0..40).collect::<Vec<_>>());
    }

    #[test]
    fn errors_panics_and_cancelling_end_it() {
        let cancel = AtomicBool::new(false);
        let fails = |_: &mut (), part: usize| {
            if part == 7 { Err(Error::damaged("seven")) } else { Ok(()) }
        };
        assert!(matches!(
            in_order(1000, &control(&cancel), || Ok(()), fails, |()| Ok(())),
            Err(Error::Damaged(_))
        ));
        let panics = |_: &mut (), part: usize| {
            if part == 3 { panic!("in a test") } else { Ok(()) }
        };
        assert!(in_order(10, &control(&cancel), || Ok(()), panics, |()| Ok(())).is_err());
        cancel.store(true, Ordering::Relaxed);
        assert!(matches!(
            in_order(10, &control(&cancel), || Ok(()), |_, _| Ok(()), |()| Ok(())),
            Err(Error::Cancelled)
        ));
    }
}
