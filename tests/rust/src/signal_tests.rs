use gd_heckler::prelude::*;
use godot::classes::Node;
use godot::prelude::*;

use crate::async_tests::MoverNode;

#[derive(GodotClass)]
#[class(base = Node, init)]
pub struct TypedEmitter {
    base: Base<Node>,
}

#[godot_api]
impl TypedEmitter {
    #[signal]
    pub fn cleared();

    #[signal]
    pub fn damage_dealt(amount: i32, source: GString);
}

#[gdtest]
fn signal_spy_records_emissions_args_and_clear(ctx: &TestContext) {
    let mover = MoverNode::new_alloc();
    ctx.add_child(&mover);

    let spy = ctx.watch_signal(&mover, "pinged");
    spy.assert_not_emitted();
    assert_eq!(spy.count(), 0);
    assert!(!spy.is_emitted());
    assert!(spy.last_args().is_none());

    mover.signals().pinged().emit(42);
    spy.assert_emitted();
    spy.assert_emitted_once();
    assert_eq!(spy.count(), 1);
    assert!(spy.is_emitted());

    let last = spy
        .last_args()
        .expect("last_args should be Some after emission");
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].to::<i64>(), 42);

    spy.clear();
    assert_eq!(spy.count(), 0);
    spy.assert_not_emitted();
    assert!(spy.last_args().is_none());

    mover.signals().pinged().emit(100);
    mover.signals().pinged().emit(200);
    spy.assert_emitted_times(2);

    let emissions = spy.emissions();
    assert_eq!(emissions.len(), 2);
    assert_eq!(emissions[0].len(), 1);
    assert_eq!(emissions[0][0].to::<i64>(), 100);
    assert_eq!(emissions[1].len(), 1);
    assert_eq!(emissions[1][0].to::<i64>(), 200);
}

#[gdtest]
async fn signal_spy_await_next_catches_delayed_signal(ctx: &TestContext) {
    let mut mover = MoverNode::new_alloc();
    mover.bind_mut().emit_ping_at_tick = 2;
    ctx.add_child(&mover);

    let spy = ctx.watch_signal(&mover, "pinged");
    let args = spy
        .await_next(10)
        .await
        .expect("expected pinged signal within 10 physics frames");

    assert_eq!(args.len(), 1);
    assert_eq!(args[0].to::<i64>(), 2);
    spy.assert_emitted_once();
}

#[gdtest]
async fn signal_spy_await_next_returns_err_on_timeout(ctx: &TestContext) {
    let mover = MoverNode::new_alloc();
    ctx.add_child(&mover);

    let spy = ctx.watch_signal(&mover, "pinged");
    let err = spy
        .await_next(2)
        .await
        .expect_err("expected await_next to return Err when signal does not fire");

    assert!(
        err.contains("pinged"),
        "expected error message to mention signal name, got: {err}"
    );
    spy.assert_not_emitted();
}

#[gdtest]
fn signal_spy_drop_safety(ctx: &TestContext) {
    // Drop SignalSpy before emitting again: must disconnect cleanly without crashing.
    let mover1 = MoverNode::new_alloc();
    ctx.add_child(&mover1);
    let spy1 = ctx.watch_signal(&mover1, "pinged");
    drop(spy1);
    mover1.signals().pinged().emit(7);

    // Free the target node before dropping SignalSpy: Drop must check is_instance_valid().
    let mover2 = MoverNode::new_alloc();
    ctx.add_child(&mover2);
    let spy2 = ctx.watch_signal(&mover2, "pinged");
    mover2.free();
    drop(spy2);
}

#[gdtest]
#[should_panic(expected = "has no signal")]
fn signal_spy_panics_on_nonexistent_signal(ctx: &TestContext) {
    let mover = MoverNode::new_alloc();
    ctx.add_child(&mover);
    let _spy = ctx.watch_signal(&mover, "nonexistent_signal");
}

#[gdtest]
fn typed_signal_spy_zero_arg_signal(ctx: &TestContext) {
    let emitter = TypedEmitter::new_alloc();
    ctx.add_child(&emitter);

    let spy: TypedSignalSpy<()> = ctx.watch_typed_signal(emitter.signals().cleared());
    spy.assert_not_emitted();
    assert_eq!(spy.last(), None);

    emitter.signals().cleared().emit();
    spy.assert_emitted_once();
    assert_eq!(spy.last(), Some(()));
    assert_eq!(spy.emissions(), vec![()]);
}

#[gdtest]
async fn typed_signal_spy_single_arg_unwrapped_and_await_next(
    ctx: &TestContext,
) -> Result<(), String> {
    let mut mover = MoverNode::new_alloc();
    mover.bind_mut().emit_ping_at_tick = 2;
    mover.bind_mut().emit_ping_value = Some(99);
    ctx.add_child(&mover);

    let spy: TypedSignalSpy<i64> = ctx.watch_typed_signal(mover.signals().pinged());
    spy.assert_not_emitted();

    mover.signals().pinged().emit(42);
    spy.assert_last(42);

    let next: i64 = spy.await_next(10).await?;
    assert_eq!(next, 99);
    spy.assert_emitted_times(2);
    spy.assert_last(99);
    assert_eq!(spy.emissions(), vec![42, 99]);
    Ok(())
}

#[gdtest]
fn typed_signal_spy_multi_arg_by_reference(ctx: &TestContext) {
    let emitter = TypedEmitter::new_alloc();
    ctx.add_child(&emitter);

    let spy: TypedSignalSpy<(i32, GString)> =
        ctx.watch_typed_signal(&emitter.signals().damage_dealt());
    spy.assert_not_emitted();

    emitter
        .signals()
        .damage_dealt()
        .emit(10, &GString::from("goblin"));
    emitter
        .signals()
        .damage_dealt()
        .emit(25, &GString::from("lava"));

    spy.assert_emitted_times(2);
    spy.assert_last((25, GString::from("lava")));
    assert_eq!(
        spy.emissions(),
        vec![(10, GString::from("goblin")), (25, GString::from("lava")),]
    );
}

#[gdtest]
fn typed_signal_spy_drop_safety(ctx: &TestContext) {
    // Drop TypedSignalSpy before emitting again: must disconnect cleanly without crashing.
    let emitter1 = TypedEmitter::new_alloc();
    ctx.add_child(&emitter1);
    let spy1 = ctx.watch_typed_signal(emitter1.signals().cleared());
    drop(spy1);
    emitter1.signals().cleared().emit();

    // Free emitter before dropping TypedSignalSpy: Drop must check is_instance_valid().
    let emitter2 = TypedEmitter::new_alloc();
    ctx.add_child(&emitter2);
    let spy2 = ctx.watch_typed_signal(emitter2.signals().damage_dealt());
    emitter2.free();
    drop(spy2);
}
