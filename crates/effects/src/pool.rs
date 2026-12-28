//! Threads that share the work on one picture. They live as long as the pool: starting new ones for each of
//! the many small steps of a frame would cost more than some of the steps.
use std::{
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Condvar, Mutex,
    },
    thread::JoinHandle,
};

/// A task that borrows from the caller of `run`, which waits until nobody uses it any more.
#[derive(Clone, Copy)]
struct Task {
    work: *const (dyn Fn(usize) + Sync),
    next: *const AtomicUsize,
    count: usize,
}

// SAFETY: the pointers are only followed while `run` waits for the workers, and what they point to is `Sync`.
unsafe impl Send for Task {}

#[derive(Default)]
struct State {
    task: Option<Task>,
    /// Goes up with every task, so that no worker takes one twice.
    round: u64,
    busy: usize,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    idle: Condvar,
    failed: AtomicBool,
}

pub struct Pool {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl Pool {
    /// `threads` counts the one that calls `run`. `start` runs first in each of the others, for example to
    /// lower its priority.
    pub fn new(threads: usize, start: fn()) -> Self {
        let shared = Arc::new(Shared::default());
        let workers = (1..threads)
            .map(|_| {
                let shared = shared.clone();
                std::thread::spawn(move || {
                    start();
                    work(&shared);
                })
            })
            .collect();
        Self { shared, workers }
    }

    /// Calls `work` with each number below `count`, in no fixed order, and returns when all are done.
    pub fn run(&self, count: usize, work: &(dyn Fn(usize) + Sync)) {
        if self.workers.is_empty() || count < 2 {
            (0..count).for_each(work);
            return;
        }
        let next = AtomicUsize::new(0);
        // SAFETY: only the lifetime changes. `task` is taken back and every worker is waited for below,
        // before `work` and `next` can end, also when `work` panics.
        let work: *const (dyn Fn(usize) + Sync) = unsafe {
            std::mem::transmute::<&(dyn Fn(usize) + Sync), &'static (dyn Fn(usize) + Sync)>(work)
        };
        let task = Task {
            work,
            next: &next,
            count,
        };
        {
            let mut state = self.shared.state.lock().unwrap();
            state.task = Some(task);
            state.round += 1;
        }
        self.shared.wake.notify_all();
        let mine = catch_unwind(AssertUnwindSafe(|| take(task)));
        let mut state = self.shared.state.lock().unwrap();
        state.task = None;
        while state.busy > 0 {
            state = self.shared.idle.wait(state).unwrap();
        }
        drop(state);
        if let Err(panic) = mine {
            resume_unwind(panic);
        }
        if self.shared.failed.swap(false, Ordering::Relaxed) {
            panic!("a drawing thread failed");
        }
    }

    /// Splits `data` into parts of `size` and calls `work` with the number of each part and the part.
    pub fn parts<T: Send>(
        &self,
        data: &mut [T],
        size: usize,
        work: impl Fn(usize, &mut [T]) + Sync,
    ) {
        let length = data.len();
        let start = Shareable(data.as_mut_ptr());
        self.run(length.div_ceil(size), &|i| {
            let from = i * size;
            // SAFETY: every `i` comes once, so no two parts overlap, and `data` is borrowed until `run` ends.
            let part = unsafe {
                std::slice::from_raw_parts_mut(start.get().add(from), size.min(length - from))
            };
            work(i, part);
        });
    }
}

struct Shareable<T>(*mut T);
// SAFETY: `parts` gives every thread its own part.
unsafe impl<T: Send> Sync for Shareable<T> {}
impl<T> Shareable<T> {
    fn get(&self) -> *mut T {
        self.0
    }
}

fn take(task: Task) {
    // SAFETY: `run` is waiting, see there.
    let (work, next) = unsafe { (&*task.work, &*task.next) };
    loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        if i >= task.count {
            return;
        }
        work(i);
    }
}

fn work(shared: &Shared) {
    let mut seen = 0;
    let mut state = shared.state.lock().unwrap();
    loop {
        if state.stop {
            return;
        }
        match state.task {
            Some(task) if state.round != seen => {
                seen = state.round;
                state.busy += 1;
                drop(state);
                if catch_unwind(AssertUnwindSafe(|| take(task))).is_err() {
                    shared.failed.store(true, Ordering::Relaxed);
                }
                state = shared.state.lock().unwrap();
                state.busy -= 1;
                if state.busy == 0 {
                    shared.idle.notify_one();
                }
            }
            _ => state = shared.wake.wait(state).unwrap(),
        }
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().stop = true;
        self.shared.wake.notify_all();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_is_worked_on_once() {
        let pool = Pool::new(4, || {});
        for size in [1, 7, 100, 5000] {
            let mut data = vec![0u32; 1000];
            for _ in 0..50 {
                pool.parts(&mut data, size, |i, part| {
                    part.iter_mut().for_each(|v| *v += i as u32 + 1)
                });
            }
            let right = |(i, v): (usize, &u32)| *v == 50 * (i / size) as u32 + 50;
            assert!(data.iter().enumerate().all(right), "{size}");
        }
    }

    #[test]
    fn a_failure_reaches_the_caller_and_the_pool_goes_on() {
        let pool = Pool::new(3, || {});
        let failed = catch_unwind(AssertUnwindSafe(|| {
            pool.run(100, &|i| assert_ne!(i, 50));
        }));
        assert!(failed.is_err());
        let sum = AtomicUsize::new(0);
        pool.run(10, &|i| {
            sum.fetch_add(i, Ordering::Relaxed);
        });
        assert_eq!(sum.into_inner(), 45);
    }
}
