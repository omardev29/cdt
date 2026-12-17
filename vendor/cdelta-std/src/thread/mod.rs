//! Owned native threads. Unjoined handles wait for their worker when dropped.

use std::{io, thread};

pub struct Thread<T>(Option<thread::JoinHandle<T>>);

pub fn spawn<T: Send + 'static>(
    worker: impl FnOnce() -> T + Send + 'static,
) -> io::Result<Thread<T>> {
    thread::Builder::new()
        .spawn(worker)
        .map(|handle| Thread(Some(handle)))
}

impl<T> Thread<T> {
    pub fn join(mut self) -> thread::Result<T> {
        self.0
            .take()
            .expect("thread handle can only be joined once")
            .join()
    }
}

impl<T> Drop for Thread<T> {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn dropping_the_handle_waits_for_the_worker() {
        let done = Arc::new(AtomicBool::new(false));
        let worker_done = Arc::clone(&done);
        let thread = spawn(move || worker_done.store(true, Ordering::Release)).unwrap();
        drop(thread);
        assert!(done.load(Ordering::Acquire));
    }

    #[test]
    fn joining_returns_the_workers_value() {
        assert_eq!(spawn(|| 42).unwrap().join().unwrap(), 42);
    }
}
