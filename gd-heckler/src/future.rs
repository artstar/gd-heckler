use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use crate::panic::{PanicInfo, catch_sync};

/// Future combinator that catches panics occurring while polling an inner future.
///
/// Once the inner future resolves or panics, it is dropped in place and will never be
/// polled again.
pub struct CatchUnwindFuture<F> {
    inner: Option<F>,
}

impl<F> CatchUnwindFuture<F> {
    pub fn new(future: F) -> Self {
        Self {
            inner: Some(future),
        }
    }
}

impl<F: Future> Future for CatchUnwindFuture<F> {
    type Output = Result<F::Output, PanicInfo>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: `inner` is structurally pinned. We never move `F` out of `inner`;
        // we only poll it in place or drop it in place via `Pin::set(_, None)`.
        let this = unsafe { self.get_unchecked_mut() };
        let mut inner_pin = unsafe { Pin::new_unchecked(&mut this.inner) };

        let poll_result = {
            let fut = inner_pin
                .as_mut()
                .as_pin_mut()
                .expect("CatchUnwindFuture polled after completion");
            catch_sync(|| fut.poll(cx))
        };

        match poll_result {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(value)) => {
                inner_pin.set(None);
                Poll::Ready(Ok(value))
            }
            Err(panic_info) => {
                // Drop the panicked future in place (catching any drop panic too just in case).
                let _ = catch_sync(|| inner_pin.set(None));
                Poll::Ready(Err(panic_info))
            }
        }
    }
}

/// Result of racing two futures with [`Select2`].
#[derive(Debug, PartialEq, Eq)]
pub enum Either<A, B> {
    Left(A),
    Right(B),
}

/// Zero-dependency future combinator that polls `first` then `second` and resolves
/// with whichever completes first.
pub struct Select2<A, B> {
    first: A,
    second: B,
}

impl<A, B> Select2<A, B> {
    pub fn new(first: A, second: B) -> Self {
        Self { first, second }
    }
}

impl<A: Future, B: Future> Future for Select2<A, B> {
    type Output = Either<A::Output, B::Output>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: Neither `first` nor `second` is ever moved after `self` is pinned.
        let this = unsafe { self.get_unchecked_mut() };

        let first = unsafe { Pin::new_unchecked(&mut this.first) };
        if let Poll::Ready(value) = first.poll(cx) {
            return Poll::Ready(Either::Left(value));
        }

        let second = unsafe { Pin::new_unchecked(&mut this.second) };
        if let Poll::Ready(value) = second.poll(cx) {
            return Poll::Ready(Either::Right(value));
        }

        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{RawWaker, RawWakerVTable, Waker};

    fn noop_waker() -> Waker {
        fn clone(_: *const ()) -> RawWaker {
            RawWaker::new(std::ptr::null(), &VTABLE)
        }
        fn noop(_: *const ()) {}
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
    }

    fn poll_until_ready<F: Future>(fut: F) -> F::Output {
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        let mut fut = Box::pin(fut);
        for _ in 0..100 {
            if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
                return v;
            }
        }
        panic!("future did not resolve within 100 polls");
    }

    struct YieldNTimes<T> {
        remaining: usize,
        value: Option<T>,
    }

    impl<T> YieldNTimes<T> {
        fn new(remaining: usize, value: T) -> Self {
            Self {
                remaining,
                value: Some(value),
            }
        }
    }

    impl<T: Unpin> Future for YieldNTimes<T> {
        type Output = T;

        fn poll(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
            if self.remaining > 0 {
                self.remaining -= 1;
                Poll::Pending
            } else {
                Poll::Ready(self.value.take().expect("polled after ready"))
            }
        }
    }

    #[test]
    fn catch_unwind_future_succeeds_after_yield() {
        let fut = CatchUnwindFuture::new(async {
            YieldNTimes::new(2, ()).await;
            "done"
        });
        assert_eq!(poll_until_ready(fut), Ok("done"));
    }

    #[test]
    fn catch_unwind_future_catches_immediate_panic() {
        let fut = CatchUnwindFuture::new(async {
            panic!("immediate boom");
        });
        let err = poll_until_ready(fut).unwrap_err();
        assert_eq!(err.message, "immediate boom");
    }

    #[test]
    fn catch_unwind_future_catches_panic_after_yield() {
        let fut = CatchUnwindFuture::new(async {
            YieldNTimes::new(2, ()).await;
            panic!("delayed boom");
        });
        let err = poll_until_ready(fut).unwrap_err();
        assert_eq!(err.message, "delayed boom");
    }

    #[test]
    fn select2_returns_left_when_first_finishes_earlier() {
        let sel = Select2::new(YieldNTimes::new(1, "fast"), YieldNTimes::new(5, "slow"));
        assert_eq!(poll_until_ready(sel), Either::Left("fast"));
    }

    #[test]
    fn select2_returns_right_when_second_finishes_earlier() {
        let sel = Select2::new(YieldNTimes::new(5, "slow"), YieldNTimes::new(1, "fast"));
        assert_eq!(poll_until_ready(sel), Either::Right("fast"));
    }

    #[test]
    fn select2_prefers_left_on_simultaneous_ready() {
        let sel = Select2::new(YieldNTimes::new(0, 1), YieldNTimes::new(0, 2));
        assert_eq!(poll_until_ready(sel), Either::Left(1));
    }
}
