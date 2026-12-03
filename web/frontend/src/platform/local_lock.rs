//! An in-process lock by name: what serialises cookie-writing requests where no cross-tab lock
//! is available (no Web Locks in the browser, a refused request, or the single desktop instance).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::rc::Rc;
use std::task::{Poll, Waker};

#[derive(Default)]
struct Lock {
    held: Cell<bool>,
    waiters: RefCell<Vec<Waker>>,
}

thread_local! {
    static LOCKS: RefCell<HashMap<String, Rc<Lock>>> = RefCell::new(HashMap::new());
}

/// Frees the lock and wakes everyone queued on it, when dropped.
struct Held(Rc<Lock>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.set(false);
        for waker in self.0.waiters.take() {
            waker.wake();
        }
    }
}

/// Runs `work` while no other work under `name` runs in this process.
pub(super) async fn exclusive<T>(name: &str, work: impl Future<Output = T>) -> T {
    let lock =
        LOCKS.with(|locks| Rc::clone(locks.borrow_mut().entry(name.to_owned()).or_default()));
    std::future::poll_fn(|cx| {
        if lock.held.replace(true) {
            lock.waiters.borrow_mut().push(cx.waker().clone());
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await;
    let _held = Held(lock);
    work.await
}

#[cfg(test)]
mod tests {
    use super::exclusive;
    use std::cell::RefCell;
    use std::future::Future as _;

    /// A future that is pending once, so the work under the lock really overlaps the other.
    async fn yield_once() {
        let mut yielded = false;
        std::future::poll_fn(|cx| {
            if yielded {
                std::task::Poll::Ready(())
            } else {
                yielded = true;
                cx.waker().wake_by_ref();
                std::task::Poll::Pending
            }
        })
        .await;
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut cx) {
                return output;
            }
        }
    }

    /// The fallback the review asked for: without Web Locks, two cookie-writing requests in one
    /// tab still never overlap, so the browser processes their `Set-Cookie`s in request order.
    #[test]
    fn work_under_one_name_never_overlaps() {
        let log = RefCell::new(Vec::new());
        let task = |label: &'static str| {
            let log = &log;
            exclusive("cookie", async move {
                log.borrow_mut().push((label, "start"));
                yield_once().await;
                log.borrow_mut().push((label, "end"));
            })
        };
        block_on(futures_util::future::join(task("a"), task("b")));
        assert_eq!(
            *log.borrow(),
            [("a", "start"), ("a", "end"), ("b", "start"), ("b", "end")]
        );
    }

    /// A caller dropped while holding the lock frees it.
    #[test]
    fn a_dropped_holder_frees_the_lock() {
        {
            let mut held = Box::pin(exclusive("dropped", yield_once()));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(held.as_mut().poll(&mut cx).is_pending());
        }
        assert_eq!(block_on(exclusive("dropped", async { 7 })), 7);
    }
}
