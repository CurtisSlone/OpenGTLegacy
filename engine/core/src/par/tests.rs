use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn every_item_is_done_once_whatever_the_thread_count() {
    for threads in [0, 1, 2, 4, 9] {
        let mut out = vec![0u32; 37];
        let parts: Vec<(usize, &mut [u32])> = out.chunks_mut(5).enumerate().collect();
        each(parts, threads, |(i, part)| {
            for (j, v) in part.iter_mut().enumerate() {
                *v += (i * 5 + j) as u32;
            }
        });
        let want: Vec<u32> = (0..37).collect();
        assert_eq!(out, want, "{threads} threads");
    }
}

#[test]
fn threads_that_cannot_start_leave_the_work_to_the_caller() {
    // a 128 TB stack, all of a 47-bit address space: it cannot be mapped, so every helper fails to start (macOS does
    // map 32 TB)
    let huge = || std::thread::Builder::new().stack_size(1 << 47);
    let mut out = vec![0u32; 20];
    let parts: Vec<(usize, &mut u32)> = out.iter_mut().enumerate().collect();
    let started = each_on(parts, 4, huge, |(i, v)| *v = i as u32 * 2);
    assert_eq!(started, 0);
    assert_eq!(out, (0..20).map(|i| i * 2).collect::<Vec<u32>>());
}

#[test]
fn nothing_to_do_starts_no_thread() {
    let n = AtomicUsize::new(0);
    assert_eq!(each(Vec::<u8>::new(), 4, |_| _ = n.fetch_add(1, Ordering::Relaxed)), 0);
    assert_eq!(n.load(Ordering::Relaxed), 0);
    assert_eq!(each(vec![1u8], 4, |_| _ = n.fetch_add(1, Ordering::Relaxed)), 0);
    assert_eq!(n.load(Ordering::Relaxed), 1);
}
