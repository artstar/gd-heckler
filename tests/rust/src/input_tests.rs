use gd_heckler::prelude::*;
use godot::classes::{INode, Input, Node};
use godot::prelude::*;

#[derive(GodotClass)]
#[class(base = Node, init)]
pub struct InputObserver {
    base: Base<Node>,
    pub saw_jump_just_pressed: bool,
    pub right_pressed_frames: u32,
}

#[godot_api]
impl INode for InputObserver {
    fn physics_process(&mut self, _delta: f64) {
        let input = Input::singleton();
        if input.is_action_just_pressed("test_jump") {
            self.saw_jump_just_pressed = true;
        }
        if input.is_action_pressed("test_right") {
            self.right_pressed_frames += 1;
        }
    }
}

#[gdtest]
fn input_press_release_and_strength(ctx: &TestContext) {
    let input = Input::singleton();
    assert!(!input.is_action_pressed("test_jump"));
    assert!(!input.is_action_pressed("test_right"));

    ctx.press_action("test_jump");
    assert!(input.is_action_pressed("test_jump"));
    assert!((input.get_action_strength("test_jump") - 1.0).abs() < 0.01);

    ctx.release_action("test_jump");
    assert!(!input.is_action_pressed("test_jump"));
    assert_eq!(input.get_action_strength("test_jump"), 0.0);

    ctx.press_action_strength("test_right", 0.5);
    assert!(input.is_action_pressed("test_right"));
    let strength = input.get_action_strength("test_right");
    assert!(
        (strength - 0.5).abs() < 0.05,
        "expected test_right strength ~0.5, got {strength}"
    );

    ctx.release_action("test_right");
    assert!(!input.is_action_pressed("test_right"));
    assert_eq!(input.get_action_strength("test_right"), 0.0);
}

#[gdtest]
async fn input_tap_action_triggers_just_pressed_and_releases(ctx: &TestContext) {
    let observer = InputObserver::new_alloc();
    ctx.add_child(&observer);

    ctx.tap_action("test_jump").await;

    assert!(
        observer.bind().saw_jump_just_pressed,
        "InputObserver should have observed is_action_just_pressed(\"test_jump\")"
    );
    assert!(
        !Input::singleton().is_action_pressed("test_jump"),
        "test_jump must be released after tap_action completes"
    );
}

#[gdtest]
async fn input_hold_action_physics_holds_for_frames_and_releases(ctx: &TestContext) {
    let observer = InputObserver::new_alloc();
    ctx.add_child(&observer);

    ctx.hold_action_physics("test_right", 4).await;

    let frames = observer.bind().right_pressed_frames;
    assert!(
        frames >= 4,
        "expected test_right to be pressed for >= 4 physics frames, observed {frames}"
    );
    assert!(
        !Input::singleton().is_action_pressed("test_right"),
        "test_right must be released after hold_action_physics completes"
    );
}

#[gdtest]
async fn input_hold_action_process_releases_after_frames(ctx: &TestContext) {
    ctx.hold_action_process("test_right", 2).await;

    assert!(
        !Input::singleton().is_action_pressed("test_right"),
        "test_right must be released after hold_action_process completes"
    );
}

#[gdtest]
#[should_panic(expected = "panic while held")]
fn input_teardown_1_panics_while_pressed(ctx: &TestContext) {
    ctx.press_action("test_right");
    assert!(Input::singleton().is_action_pressed("test_right"));
    panic!("panic while held");
}

#[gdtest]
fn input_teardown_2_verifies_released() {
    assert!(
        !Input::singleton().is_action_pressed("test_right"),
        "test_right must have been automatically released by previous test teardown"
    );
}
