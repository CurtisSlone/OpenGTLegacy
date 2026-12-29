//! Work split over a few threads that never fails for want of a thread.
//!
//! [`each`] hands items out from one shared list, in order, to up to `threads` threads; the calling thread is one of
//! them. A helper thread that cannot start (the OS refused it: a memory limit such as `ulimit -v`, too many threads)
//! is not an error: the threads that did start, and always the calling thread, take what is left. Each item is done
//! whole by one thread, so the results do not depend on how many threads ran.

use std::sync::{Mutex, PoisonError};

/// Runs `work` once for each of `items` on up to `threads` threads (the calling thread included), each item by one
/// of them; returns when all are done. Returns the helper threads that started (0: all on the calling thread).
/// A panic in `work` is passed on to the caller once every thread has stopped, as [`std::thread::scope`] does.
pub fn each<T: Send, F: Fn(T) + Sync>(items: Vec<T>, threads: usize, work: F) -> usize {
    each_on(items, threads, std::thread::Builder::new, work)
}

/// [`each`] with the helper threads made by `builder` (the tests ask for threads that cannot start).
fn each_on<T: Send, F: Fn(T) + Sync>(
    items: Vec<T>,
    threads: usize,
    builder: impl Fn() -> std::thread::Builder,
    work: F,
) -> usize {
    let helpers = threads.max(1).min(items.len()).saturating_sub(1);
    let queue = Mutex::new(items.into_iter());
    let run = || {
        loop {
            // the lock is let go before the work: the others take items meanwhile (the closure only borrows, so
            // each helper gets a copy of it)
            let next = queue.lock().unwrap_or_else(PoisonError::into_inner).next();
            match next {
                Some(t) => work(t),
                None => break,
            }
        }
    };
    std::thread::scope(|s| {
        let mut started = 0;
        for _ in 0..helpers {
            if builder().spawn_scoped(s, run).is_err() {
                break;
            }
            started += 1;
        }
        run();
        started
    })
}

/// The threads worth using for CPU work: the machine's parallelism, at most `cap` (1 when unknown).
pub fn threads(cap: usize) -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(cap.max(1)))
}

#[cfg(test)]
mod tests;
