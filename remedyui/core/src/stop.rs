//! Stopping a conversion part-way. [`with_stop`] runs work under a stop check that the
//! converter's loops look at (each pitch frame, each Basic Pitch window, the stages between
//! them), on the calling thread and on every worker thread the converter starts. Once it says
//! stop, the remaining work runs out in moments and returns early with whatever it has: the
//! caller drops that result.

use std::cell::RefCell;
use std::sync::Arc;

/// Answers "stop now?"; called often, from several threads.
pub type StopCheck = Arc<dyn Fn() -> bool + Send + Sync>;

thread_local! {
    static CHECK: RefCell<Option<StopCheck>> = const { RefCell::new(None) };
}

/// Runs `f` with `check` as this thread's stop check (restored afterwards, panics too).
pub fn with_stop<T>(check: StopCheck, f: impl FnOnce() -> T) -> T {
    inherit(Some(check), f)
}

/// True once the stop check in force says stop (never without one).
pub fn stopped() -> bool {
    CHECK.with(|c| c.borrow().as_ref().is_some_and(|f| f()))
}

/// The stop check in force, for a worker thread to [`inherit`].
pub(crate) fn current() -> Option<StopCheck> {
    CHECK.with(|c| c.borrow().clone())
}

/// Runs `f` under `check` (a worker thread taking its parent's).
pub(crate) fn inherit<T>(check: Option<StopCheck>, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<StopCheck>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            CHECK.with(|c| *c.borrow_mut() = previous);
        }
    }
    let _restore = Restore(CHECK.with(|c| c.replace(check)));
    f()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn the_check_holds_inside_and_on_inheriting_threads_only() {
        let flag = Arc::new(AtomicBool::new(false));
        let f = flag.clone();
        assert!(!stopped());
        with_stop(Arc::new(move || f.load(Ordering::Relaxed)), || {
            assert!(!stopped());
            flag.store(true, Ordering::Relaxed);
            assert!(stopped());
            let parent = current();
            std::thread::scope(|s| {
                s.spawn(|| assert!(!stopped(), "a plain thread has no check"));
                s.spawn(move || inherit(parent, || assert!(stopped())));
            });
        });
        assert!(!stopped(), "restored after the scope");
    }
}
