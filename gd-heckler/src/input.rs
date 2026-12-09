use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt;
use std::rc::Rc;

use godot::classes::Input;
use godot::obj::Singleton;

/// Tracks input actions pressed through [`crate::TestContext`] so they are always
/// released during test teardown, even if the test panics or times out.
#[derive(Debug, Default)]
pub(crate) struct InputTracker {
    pressed: BTreeSet<String>,
}

impl InputTracker {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn record_press(&mut self, action: &str) {
        self.pressed.insert(action.to_string());
    }

    pub(crate) fn record_release(&mut self, action: &str) {
        self.pressed.remove(action);
    }

    pub(crate) fn take_all(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pressed).into_iter().collect()
    }

    #[cfg(test)]
    fn is_tracked(&self, action: &str) -> bool {
        self.pressed.contains(action)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.pressed.len()
    }
}

pub(crate) fn press_action(tracker: &Rc<RefCell<InputTracker>>, action: &str) {
    Input::singleton().action_press(action);
    tracker.borrow_mut().record_press(action);
}

pub(crate) fn press_action_strength(
    tracker: &Rc<RefCell<InputTracker>>,
    action: &str,
    strength: f32,
) {
    Input::singleton()
        .action_press_ex(action)
        .strength(strength)
        .done();
    tracker.borrow_mut().record_press(action);
}

pub(crate) fn release_action(tracker: &Rc<RefCell<InputTracker>>, action: &str) {
    tracker.borrow_mut().record_release(action);
    Input::singleton().action_release(action);
}

pub(crate) fn release_all(tracker: &Rc<RefCell<InputTracker>>) {
    let actions = tracker.borrow_mut().take_all();
    if !actions.is_empty() {
        let mut input = Input::singleton();
        for action in actions {
            input.action_release(action.as_str());
        }
    }
}

/// RAII guard that holds an input action pressed and releases it automatically when dropped.
///
/// Created via [`crate::TestContext::hold_action`] or
/// [`crate::TestContext::hold_action_strength`]. Guaranteed to release the action even if the
/// test returns early, panics, or times out.
#[must_use = "ActionGuard releases the action immediately if dropped"]
pub struct ActionGuard {
    tracker: Rc<RefCell<InputTracker>>,
    action: Option<String>,
}

impl ActionGuard {
    pub(crate) fn press(tracker: Rc<RefCell<InputTracker>>, action: &str) -> Self {
        press_action(&tracker, action);
        Self {
            tracker,
            action: Some(action.to_string()),
        }
    }

    pub(crate) fn press_strength(
        tracker: Rc<RefCell<InputTracker>>,
        action: &str,
        strength: f32,
    ) -> Self {
        press_action_strength(&tracker, action, strength);
        Self {
            tracker,
            action: Some(action.to_string()),
        }
    }

    /// Explicitly releases the held action now instead of waiting for the guard to drop.
    pub fn release(mut self) {
        if let Some(action) = self.action.take() {
            release_action(&self.tracker, &action);
        }
    }
}

impl fmt::Debug for ActionGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionGuard")
            .field("action", &self.action)
            .finish()
    }
}

impl Drop for ActionGuard {
    fn drop(&mut self) {
        if let Some(action) = self.action.take() {
            release_action(&self.tracker, &action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_records_deduplicates_and_drains_actions() {
        let mut tracker = InputTracker::new();
        assert_eq!(tracker.len(), 0);

        tracker.record_press("move_right");
        tracker.record_press("jump");
        tracker.record_press("jump");
        assert_eq!(tracker.len(), 2);
        assert!(tracker.is_tracked("jump"));
        assert!(tracker.is_tracked("move_right"));

        tracker.record_release("jump");
        assert!(!tracker.is_tracked("jump"));
        assert_eq!(tracker.len(), 1);

        let remaining = tracker.take_all();
        assert_eq!(remaining, vec!["move_right"]);
        assert_eq!(tracker.len(), 0);
        assert!(tracker.take_all().is_empty());
    }

    #[test]
    fn release_all_on_empty_tracker_is_noop() {
        let tracker = Rc::new(RefCell::new(InputTracker::new()));
        // Safe to call outside Godot when no actions are tracked.
        release_all(&tracker);
        assert_eq!(tracker.borrow().len(), 0);
    }
}
