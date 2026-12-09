use std::cell::RefCell;
use std::fmt;
use std::ops::Deref;
use std::rc::Rc;

use godot::builtin::{Callable, Variant};
use godot::classes::{Object, SceneTree};
use godot::global::Error;
use godot::meta::FromGodot;
use godot::meta::conv::ParamTuple;
use godot::obj::{Gd, Inherits, WithSignals};
use godot::signal::TypedSignal;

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

/// Maps a `godot-rust` [`TypedSignal`] parameter tuple `Ps` to an ergonomic Rust payload
/// type [`Output`](Self::Output) for [`TypedSignalSpy`].
///
/// - `()` maps to `()` (0-argument signal).
/// - `(A,)` maps to `A` (unwrapped 1-argument signal, so a signal like `exploded(pos: Vector2)`
///   yields `TypedSignalSpy<Vector2>` rather than `TypedSignalSpy<(Vector2,)>`).
/// - `(A, B)` through `(A, B, C, D, E, F, G, H)` map to the corresponding Rust tuple.
pub trait SignalPayload: Sized + 'static {
    /// Decoded Rust payload type stored for each recorded emission.
    type Output: 'static;

    /// Converts raw Godot signal [`Variant`] arguments into [`Self::Output`].
    fn from_variants(args: &[&Variant]) -> Self::Output;
}

impl SignalPayload for () {
    type Output = ();

    fn from_variants(args: &[&Variant]) -> Self::Output {
        assert!(
            args.is_empty(),
            "TypedSignalSpy expected 0 signal arguments, got {}",
            args.len()
        );
    }
}

impl<A> SignalPayload for (A,)
where
    A: FromGodot + Clone + 'static,
{
    type Output = A;

    fn from_variants(args: &[&Variant]) -> Self::Output {
        assert_eq!(
            args.len(),
            1,
            "TypedSignalSpy expected 1 signal argument, got {}",
            args.len()
        );
        A::from_variant(args[0])
    }
}

macro_rules! impl_signal_payload_tuple {
    ($count:expr => $(($idx:tt, $ty:ident)),+ $(,)?) => {
        impl<$($ty),+> SignalPayload for ($($ty,)+)
        where
            $($ty: FromGodot + Clone + 'static,)+
        {
            type Output = ($($ty,)+);

            fn from_variants(args: &[&Variant]) -> Self::Output {
                assert_eq!(
                    args.len(),
                    $count,
                    "TypedSignalSpy expected {} signal arguments, got {}",
                    $count,
                    args.len(),
                );
                ($($ty::from_variant(args[$idx]),)+)
            }
        }
    };
}

impl_signal_payload_tuple!(2 => (0, A), (1, B));
impl_signal_payload_tuple!(3 => (0, A), (1, B), (2, C));
impl_signal_payload_tuple!(4 => (0, A), (1, B), (2, C), (3, D));
impl_signal_payload_tuple!(5 => (0, A), (1, B), (2, C), (3, D), (4, E));
impl_signal_payload_tuple!(6 => (0, A), (1, B), (2, C), (3, D), (4, E), (5, F));
impl_signal_payload_tuple!(7 => (0, A), (1, B), (2, C), (3, D), (4, E), (5, F), (6, G));
impl_signal_payload_tuple!(8 => (0, A), (1, B), (2, C), (3, D), (4, E), (5, F), (6, G), (7, H));

/// Marker types used to disambiguate [`IntoTypedSignal`] blanket implementations.
#[doc(hidden)]
pub mod signal_marker {
    pub struct ByValue;
    pub struct ByDeref;
    pub struct ByRefDeref;
}

/// Conversion trait allowing [`crate::TestContext::watch_typed_signal`] to accept
/// `godot-rust` typed signals by value or by reference — including both concrete
/// `#[signal]` wrapper types (`node.signals().my_signal()`, `&node.signals().my_signal()`)
/// and bare [`TypedSignal`] values (`TypedSignal`, `&TypedSignal`).
pub trait IntoTypedSignal<'c, C: WithSignals, Ps: ParamTuple, Marker = signal_marker::ByDeref> {
    /// Borrows the underlying [`TypedSignal`].
    fn as_typed_signal(&self) -> &TypedSignal<'c, C, Ps>;
}

impl<'c, C: WithSignals, Ps: ParamTuple> IntoTypedSignal<'c, C, Ps, signal_marker::ByValue>
    for TypedSignal<'c, C, Ps>
{
    fn as_typed_signal(&self) -> &TypedSignal<'c, C, Ps> {
        self
    }
}

impl<'c, C, Ps, S> IntoTypedSignal<'c, C, Ps, signal_marker::ByDeref> for S
where
    C: WithSignals,
    Ps: ParamTuple,
    S: Deref<Target = TypedSignal<'c, C, Ps>>,
{
    fn as_typed_signal(&self) -> &TypedSignal<'c, C, Ps> {
        self
    }
}

impl<'c, C, Ps, S> IntoTypedSignal<'c, C, Ps, signal_marker::ByRefDeref> for &S
where
    C: WithSignals,
    Ps: ParamTuple,
    S: Deref<Target = TypedSignal<'c, C, Ps>>,
{
    fn as_typed_signal(&self) -> &TypedSignal<'c, C, Ps> {
        self
    }
}

/// Type-safe spy that records decoded Rust payloads of a Godot [`TypedSignal`] and
/// automatically disconnects when dropped.
///
/// Created via [`crate::TestContext::watch_typed_signal`].
pub struct TypedSignalSpy<P> {
    object: Gd<Object>,
    signal_name: String,
    callable: Callable,
    emissions: Rc<RefCell<Vec<P>>>,
    tree: Gd<SceneTree>,
}

impl<P: 'static> TypedSignalSpy<P> {
    pub(crate) fn new<'c, C, Ps, M>(
        signal: impl IntoTypedSignal<'c, C, Ps, M>,
        tree: Gd<SceneTree>,
    ) -> Self
    where
        C: WithSignals,
        Ps: ParamTuple + SignalPayload<Output = P>,
    {
        let untyped = signal.as_typed_signal().to_untyped();
        let signal_name = untyped.name().to_string();
        let mut obj = untyped.object().unwrap_or_else(|| {
            panic!(
                "TestContext::watch_typed_signal(): cannot watch signal '{signal_name}' on a freed/invalid object"
            )
        });
        assert!(
            obj.is_instance_valid(),
            "TestContext::watch_typed_signal(): cannot watch signal '{signal_name}' on a freed/invalid object"
        );

        let emissions = Rc::new(RefCell::new(Vec::new()));
        let emissions_for_cb = Rc::clone(&emissions);
        let callable = Callable::from_fn(
            format!("gd_heckler_typed_spy_{signal_name}"),
            move |args: &[&Variant]| {
                let decoded = Ps::from_variants(args);
                emissions_for_cb.borrow_mut().push(decoded);
                Variant::nil()
            },
        );

        let err = obj.connect(signal_name.as_str(), &callable);
        assert_eq!(
            err,
            Error::OK,
            "TestContext::watch_typed_signal(): failed to connect to signal '{signal_name}' on '{}' (Godot Error: {err:?})",
            obj.get_class()
        );

        Self {
            object: obj,
            signal_name,
            callable,
            emissions,
            tree,
        }
    }
}

impl<P> TypedSignalSpy<P> {
    /// Returns the total number of recorded signal emissions since creation or last [`clear`](Self::clear).
    pub fn count(&self) -> usize {
        self.emissions.borrow().len()
    }

    /// Returns `true` if the signal has been emitted at least once.
    pub fn is_emitted(&self) -> bool {
        !self.emissions.borrow().is_empty()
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

    /// Panics if the signal has not been emitted or if its most recent payload does not equal `expected`.
    #[track_caller]
    pub fn assert_last(&self, expected: P)
    where
        P: PartialEq + fmt::Debug,
    {
        let emissions = self.emissions.borrow();
        let Some(actual) = emissions.last() else {
            panic!(
                "expected signal '{}' to be emitted with `{expected:?}`, but it was not emitted",
                self.signal_name
            );
        };
        assert_eq!(
            actual, &expected,
            "signal '{}' last emission mismatch",
            self.signal_name
        );
    }
}

impl<P: Clone> TypedSignalSpy<P> {
    /// Returns a cloned snapshot of all recorded signal payloads.
    pub fn emissions(&self) -> Vec<P> {
        self.emissions.borrow().clone()
    }

    /// Returns the payload of the most recent signal emission, or `None` if not yet emitted.
    pub fn last(&self) -> Option<P> {
        self.emissions.borrow().last().cloned()
    }

    /// Waits for a new emission after the current [`count`](Self::count), polling across
    /// up to `max_physics_frames` physics frames.
    ///
    /// Returns the decoded payload of the newly emitted signal, or `Err(String)` if the signal
    /// was not emitted within `max_physics_frames` physics frames.
    pub async fn await_next(&self, max_physics_frames: usize) -> Result<P, String> {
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

impl<P> fmt::Debug for TypedSignalSpy<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypedSignalSpy")
            .field("signal_name", &self.signal_name)
            .field("count", &self.count())
            .finish()
    }
}

impl<P> Drop for TypedSignalSpy<P> {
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
