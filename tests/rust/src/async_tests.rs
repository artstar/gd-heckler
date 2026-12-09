use std::time::{Duration, Instant};

use gd_heckler::prelude::*;
use godot::classes::{Engine, INode2D, Node2D};
use godot::prelude::*;

#[derive(GodotClass)]
#[class(base = Node2D, init)]
pub struct MoverNode {
    base: Base<Node2D>,
    physics_ticks: u32,
    process_ticks: u32,
    #[init(val = 5.0)]
    step_x: f32,
    #[init(val = 0)]
    pub(crate) emit_ping_at_tick: u32,
    pub(crate) emit_ping_value: Option<i64>,
}

#[godot_api]
impl MoverNode {
    #[signal]
    pub fn pinged(value: i64);
}

#[godot_api]
impl INode2D for MoverNode {
    fn physics_process(&mut self, _delta: f64) {
        self.physics_ticks += 1;
        let step_x = self.step_x;
        let pos = self.base().get_position();
        self.base_mut()
            .set_position(Vector2::new(pos.x + step_x, pos.y));

        if self.emit_ping_at_tick > 0 && self.physics_ticks == self.emit_ping_at_tick {
            let value = self
                .emit_ping_value
                .unwrap_or_else(|| i64::from(self.physics_ticks));
            self.signals().pinged().emit(value);
        }
    }

    fn process(&mut self, _delta: f64) {
        self.process_ticks += 1;
    }
}

#[gdtest]
async fn await_next_physics_frame(ctx: &TestContext) {
    let before = Engine::singleton().get_physics_frames();
    ctx.next_physics_frame().await;
    let after = Engine::singleton().get_physics_frames();
    assert!(
        after > before,
        "expected physics frame count to advance (before={before}, after={after})"
    );
}

#[gdtest]
async fn await_physics_frames(ctx: &TestContext) {
    let before = Engine::singleton().get_physics_frames();
    ctx.physics_frames(5).await;
    let after = Engine::singleton().get_physics_frames();
    assert!(
        after >= before + 5,
        "expected at least 5 physics frames (before={before}, after={after})"
    );
}

#[gdtest]
async fn await_next_process_frame(ctx: &TestContext) {
    let before = Engine::singleton().get_process_frames();
    ctx.next_process_frame().await;
    let after = Engine::singleton().get_process_frames();
    assert!(
        after > before,
        "expected process frame count to advance (before={before}, after={after})"
    );
}

#[gdtest]
async fn await_process_frames(ctx: &TestContext) {
    let before = Engine::singleton().get_process_frames();
    ctx.process_frames(3).await;
    let after = Engine::singleton().get_process_frames();
    assert!(
        after >= before + 3,
        "expected at least 3 process frames (before={before}, after={after})"
    );
}

#[gdtest]
async fn await_wait_seconds(ctx: &TestContext) {
    let start = Instant::now();
    ctx.wait_seconds(0.05).await;
    let elapsed = start.elapsed();
    assert!(
        elapsed >= Duration::from_millis(35),
        "expected wait_seconds(0.05) to wait ~50ms, elapsed={elapsed:?}"
    );
}

#[gdtest]
async fn await_wait_until_physics_moves_node(ctx: &TestContext) {
    let mover = MoverNode::new_alloc();
    ctx.add_child(&mover);

    ctx.wait_until_physics(30, || mover.get_position().x >= 25.0)
        .await
        .expect("mover should move past x = 25.0 within 30 physics frames");

    assert!(mover.get_position().x >= 25.0);
    assert!(mover.bind().physics_ticks >= 5);
}

#[gdtest]
async fn await_wait_until_process_ticks_node(ctx: &TestContext) {
    let mover = MoverNode::new_alloc();
    ctx.add_child(&mover);

    ctx.wait_until_process(30, || mover.bind().process_ticks >= 3)
        .await
        .expect("mover should receive 3 process ticks within 30 frames");

    assert!(mover.bind().process_ticks >= 3);
}

#[gdtest]
async fn await_godot_timer_and_custom_signal_futures(ctx: &TestContext) {
    let mut tree = ctx.tree();
    let timer = tree.create_timer(0.02);
    timer.signals().timeout().to_future().await;

    let mut mover = MoverNode::new_alloc();
    mover.bind_mut().emit_ping_at_tick = 2;
    ctx.add_child(&mover);

    let (tick_value,) = mover.signals().pinged().to_future().await;
    assert_eq!(tick_value, 2);
}

#[gdtest]
#[should_panic(expected = "async boom")]
async fn async_should_panic_after_await(ctx: &TestContext) {
    ctx.physics_frames(2).await;
    panic!("async boom after 2 frames");
}

#[gdtest]
async fn async_returning_result(ctx: &TestContext) -> Result<(), String> {
    ctx.next_physics_frame().await;
    Ok(())
}

#[gdtest]
async fn wait_until_macros_succeed_when_condition_met(ctx: &TestContext) -> Result<(), String> {
    let mover = MoverNode::new_alloc();
    ctx.add_child(&mover);

    wait_until_physics!(ctx, 20, mover.get_position().x >= 10.0)?;
    assert!(mover.get_position().x >= 10.0);

    wait_until_process!(ctx, 10, mover.bind().process_ticks >= 2, "mover processes")?;
    assert!(mover.bind().process_ticks >= 2);
    Ok(())
}

#[gdtest]
async fn wait_until_macros_include_expression_context_and_location_on_timeout(ctx: &TestContext) {
    let phys_err = wait_until_physics!(ctx, 2, 1 == 2).unwrap_err();
    assert!(
        phys_err.contains("1 == 2"),
        "expected stringified condition in error, got: {phys_err}"
    );
    assert!(
        phys_err.contains("async_tests.rs:"),
        "expected file:line in error, got: {phys_err}"
    );

    let proc_err = wait_until_process!(ctx, 2, 1 == 2, "custom {}", 42).unwrap_err();
    assert!(
        proc_err.contains("1 == 2"),
        "expected stringified condition in error, got: {proc_err}"
    );
    assert!(
        proc_err.contains("custom 42"),
        "expected formatted context in error, got: {proc_err}"
    );
    assert!(
        proc_err.contains("async_tests.rs:"),
        "expected file:line in error, got: {proc_err}"
    );
}
