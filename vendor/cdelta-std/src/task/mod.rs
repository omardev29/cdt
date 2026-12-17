//! Single-threaded coroutine execution.

use std::{
    future::{Future, poll_fn},
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread,
};

struct WakeThread(thread::Thread);

impl Wake for WakeThread {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

pub fn run<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(WakeThread(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

pub async fn yield_now() {
    let mut yielded = false;
    poll_fn(|context| {
        if yielded {
            Poll::Ready(())
        } else {
            yielded = true;
            context.waker().wake_by_ref();
            Poll::Pending
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yields_then_resumes_on_the_same_thread() {
        let caller = thread::current().id();
        assert_eq!(
            run(async {
                yield_now().await;
                thread::current().id()
            }),
            caller
        );
    }
}
