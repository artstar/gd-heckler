use std::any::Any;
use std::cell::{Cell, RefCell};
use std::fmt;
use std::panic::{AssertUnwindSafe, PanicHookInfo};
use std::sync::Arc;

/// Information captured from a caught panic during test execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanicInfo {
    pub message: String,
    pub location: Option<String>,
}

impl fmt::Display for PanicInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.location {
            Some(loc) => write!(f, "panicked at {loc}: {}", self.message),
            None => write!(f, "panicked: {}", self.message),
        }
    }
}

thread_local! {
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    static LAST_PANIC: RefCell<Option<PanicInfo>> = const { RefCell::new(None) };
}

struct CaptureScope {
    prev_capturing: bool,
}

impl CaptureScope {
    fn enter() -> Self {
        LAST_PANIC.with(|cell| {
            *cell.borrow_mut() = None;
        });
        let prev_capturing = CAPTURING.with(|c| {
            let prev = c.get();
            c.set(true);
            prev
        });
        Self { prev_capturing }
    }
}

impl Drop for CaptureScope {
    fn drop(&mut self) {
        CAPTURING.with(|c| c.set(self.prev_capturing));
    }
}

type PanicHook = dyn Fn(&PanicHookInfo<'_>) + Send + Sync + 'static;

/// RAII guard that installs a panic hook to capture panic payloads and source locations
/// while tests are executing, suppressing raw panic output for captured test panics.
///
/// Any panic occurring outside a [`catch_sync`] / [`crate::future::CatchUnwindFuture`]
/// capture scope is forwarded to the previously installed panic hook.
/// The previous hook is restored when this guard is dropped.
pub struct PanicCaptureGuard {
    previous_hook: Option<Arc<PanicHook>>,
}

impl PanicCaptureGuard {
    /// Installs the test panic-capture hook and returns a guard that restores the previous hook on drop.
    pub fn install() -> Self {
        let prev: Arc<PanicHook> = Arc::from(std::panic::take_hook());
        let prev_for_hook = Arc::clone(&prev);

        std::panic::set_hook(Box::new(move |info| {
            let capturing = CAPTURING.with(Cell::get);
            if capturing {
                let message = extract_payload_message(info.payload());
                let location = info
                    .location()
                    .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()));
                LAST_PANIC.with(|cell| {
                    *cell.borrow_mut() = Some(PanicInfo { message, location });
                });
            } else {
                prev_for_hook(info);
            }
        }));

        Self {
            previous_hook: Some(prev),
        }
    }
}

impl Drop for PanicCaptureGuard {
    fn drop(&mut self) {
        if let Some(prev) = self.previous_hook.take() {
            std::panic::set_hook(Box::new(move |info| prev(info)));
        }
    }
}

/// Executes a closure inside `std::panic::catch_unwind`, returning [`PanicInfo`] on panic.
pub fn catch_sync<F, R>(f: F) -> Result<R, PanicInfo>
where
    F: FnOnce() -> R,
{
    let _scope = CaptureScope::enter();
    match std::panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => Ok(value),
        Err(payload) => Err(take_or_build_panic_info(payload)),
    }
}

fn take_or_build_panic_info(payload: Box<dyn Any + Send>) -> PanicInfo {
    let captured = LAST_PANIC.with(|cell| cell.borrow_mut().take());
    match captured {
        Some(info) => info,
        None => PanicInfo {
            message: extract_payload_message(payload.as_ref()),
            location: None,
        },
    }
}

fn extract_payload_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "Box<dyn Any>".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static HOOK_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn catch_sync_returns_ok_on_success() {
        let res = catch_sync(|| 42);
        assert_eq!(res, Ok(42));
    }

    #[test]
    fn catch_sync_captures_str_and_string_panics_with_location() {
        let _lock = HOOK_TEST_LOCK.lock().unwrap();
        let _guard = PanicCaptureGuard::install();

        let err1 = catch_sync(|| panic!("static message")).unwrap_err();
        assert_eq!(err1.message, "static message");
        assert!(
            err1.location
                .as_deref()
                .is_some_and(|l| l.contains("panic.rs")),
            "expected location in panic.rs, got {:?}",
            err1.location
        );

        let err2 = catch_sync(|| panic!("formatted {}", 123)).unwrap_err();
        assert_eq!(err2.message, "formatted 123");
        assert!(err2.location.is_some());
    }

    #[test]
    fn panic_info_display() {
        let with_loc = PanicInfo {
            message: "boom".into(),
            location: Some("src/lib.rs:10:5".into()),
        };
        assert_eq!(with_loc.to_string(), "panicked at src/lib.rs:10:5: boom");

        let without_loc = PanicInfo {
            message: "boom".into(),
            location: None,
        };
        assert_eq!(without_loc.to_string(), "panicked: boom");
    }
}
