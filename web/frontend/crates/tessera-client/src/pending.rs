//! A result several tasks can await, delivered once by whoever produces it.

use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Poll, Waker};

/// A value not yet known, awaited by any number of tasks on one thread.
///
/// What lets a refresh outlive the caller that started it: the host runs the refresh on a task
/// of its own and every caller awaits this, so a caller dropped mid-refresh (a screen left, a
/// resource restarted) cancels its wait, never the request.
pub struct Pending<T> {
    state: Rc<RefCell<State<T>>>,
}

struct State<T> {
    value: Option<T>,
    wakers: Vec<Waker>,
}

impl<T> Clone for Pending<T> {
    fn clone(&self) -> Self {
        Self {
            state: Rc::clone(&self.state),
        }
    }
}

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self {
            state: Rc::new(RefCell::new(State {
                value: None,
                wakers: Vec::new(),
            })),
        }
    }
}

impl<T: Copy> Pending<T> {
    /// Delivers `value` to every waiter, present and future.
    pub fn resolve(&self, value: T) {
        let wakers = {
            let mut state = self.state.borrow_mut();
            state.value = Some(value);
            std::mem::take(&mut state.wakers)
        };
        for waker in wakers {
            waker.wake();
        }
    }

    /// Waits for the value.
    pub async fn wait(&self) -> T {
        std::future::poll_fn(|cx| {
            let mut state = self.state.borrow_mut();
            if let Some(value) = state.value {
                Poll::Ready(value)
            } else {
                state.wakers.push(cx.waker().clone());
                Poll::Pending
            }
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::Pending;
    use crate::test_executor::{block_on, yield_once};

    #[test]
    fn every_waiter_gets_the_value_however_late_it_arrives() {
        let pending = Pending::default();
        let producer = pending.clone();
        let (first, second, ()) = block_on(futures_util::future::join3(
            pending.wait(),
            pending.wait(),
            async move {
                yield_once().await;
                producer.resolve(7);
            },
        ));
        assert_eq!((first, second), (7, 7));
        assert_eq!(block_on(pending.wait()), 7);
    }
}
