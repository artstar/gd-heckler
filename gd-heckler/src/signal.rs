use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use godot::builtin::{Callable, Variant};
use godot::classes::{Object, SceneTree};
use godot::global::Error;
use godot::obj::{Gd, Inherits};

/// Records emissions of a Godot signal on a target [`Object`] and automatically
/// disconnects when dropped.
///
/// Created via [`crate::TestContext::watch_signal`].
pub struct SignalSpy {
    object: Gd<Object>,
    signal_name: String,
    callable: Callable,
    emissions: Rc<RefCell<Vec<Vec<Variant>>>>,
    tree: Gd<SceneTree>,
}

impl SignalSpy {
    pub(crate) fn new<T: Inherits<Object>>(
        object: &Gd<T>,
        signal: &str,
        tree: Gd<SceneTree>,
    ) -> Self {
        let mut obj = object.clone().upcast::<Object>();
        assert!(
            obj.is_instance_valid(),
            "TestContext::watch_signal(): cannot watch signal '{signal}' on a freed/invalid object"
        );
        assert!(
            obj.has_signal(signal),
            "TestContext::watch_signal(): object of class '{}' has no signal '{signal}'",
            obj.get_class()
        );

        let emissions = Rc::new(RefCell::new(Vec::new()));
        let emissions_for_cb = Rc::clone(&emissions);
        let callable = Callable::from_fn(
            format!("gd_heckler_spy_{signal}"),
            move |args: &[&Variant]| {
                let cloned: Vec<Variant> = args.iter().map(|v| (*v).clone()).collect();
                emissions_for_cb.borrow_mut().push(cloned);
                Variant::nil()
            },
        );

        let err = obj.connect(signal, &callable);
        assert_eq!(
            err,
            Error::OK,
            "TestContext::watch_signal(): failed to connect to signal '{signal}' on '{}' (Godot Error: {err:?})",
            obj.get_class()
        );

        Self {
            object: obj,
            signal_name: signal.to_string(),
            callable,
            emissions,
            tree,
        }
    }

    /// Returns the total number of recorded signal emissions since creation or last [`clear`](Self::clear).
    pub fn count(&self) -> usize {
        self.emissions.borrow().len()
    }

    /// Returns `true` if the signal has been emitted at least once.
    pub fn is_emitted(&self) -> bool {
        !self.emissions.borrow().is_empty()
    }

    /// Returns a cloned snapshot of all recorded emissions and their [`Variant`] arguments.
    pub fn emissions(&self) -> Vec<Vec<Variant>> {
        self.emissions.borrow().clone()
    }

    /// Returns the arguments of the most recent signal emission, or `None` if not yet emitted.
    pub fn last_args(&self) -> Option<Vec<Variant>> {
        self.emissions.borrow().last().cloned()
    }

    /// Clears all recorded emissions without disconnecting the spy.
    pub fn clear(&self) {
        self.emissions.borrow_mut().clear();
    }

    /// Panics if the signal has not been emitted at least once.
    #[track_caller]
    pub fn assert_emitted(&self) {
        assert!(
            self.is_emitted(),
            "expected signal '{}' to be emitted at least once, but it was not emitted",
            self.signal_name
        );
    }

    /// Panics if the signal was not emitted exactly once.
    #[track_caller]
    pub fn assert_emitted_once(&self) {
        let count = self.count();
        assert_eq!(
            count, 1,
            "expected signal '{}' to be emitted exactly once, but it was emitted {count} time(s)",
            self.signal_name
        );
    }

    /// Panics if the signal emission count does not equal `expected`.
    #[track_caller]
    pub fn assert_emitted_times(&self, expected: usize) {
        let count = self.count();
        assert_eq!(
            count, expected,
            "expected signal '{}' to be emitted {expected} time(s), but it was emitted {count} time(s)",
            self.signal_name
        );
    }

    /// Panics if the signal has been emitted one or more times.
    #[track_caller]
    pub fn assert_not_emitted(&self) {
        let count = self.count();
        assert_eq!(
            count, 0,
            "expected signal '{}' not to be emitted, but it was emitted {count} time(s)",
            self.signal_name
        );
    }

    /// Waits for a new emission after the current [`count`](Self::count), polling across
    /// up to `max_physics_frames` physics frames.
    ///
    /// Returns the arguments of the newly emitted signal, or `Err(String)` if the signal
    /// was not emitted within `max_physics_frames` physics frames.
    pub async fn await_next(&self, max_physics_frames: usize) -> Result<Vec<Variant>, String> {
        let initial_count = self.count();
        for _ in 0..max_physics_frames {
            self.tree.signals().physics_frame().to_future().await;
            let emissions = self.emissions.borrow();
            if emissions.len() > initial_count {
                return Ok(emissions[initial_count].clone());
            }
        }
        Err(format!(
            "signal '{}' was not emitted within {max_physics_frames} physics frame(s)",
            self.signal_name
        ))
    }
}

impl fmt::Debug for SignalSpy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignalSpy")
            .field("signal_name", &self.signal_name)
            .field("count", &self.count())
            .finish()
    }
}

impl Drop for SignalSpy {
    fn drop(&mut self) {
        if self.object.is_instance_valid()
            && self
                .object
                .is_connected(self.signal_name.as_str(), &self.callable)
        {
            self.object
                .disconnect(self.signal_name.as_str(), &self.callable);
        }
    }
}
