use gd_heckler::prelude::*;
use gd_heckler::registry::{IgnoreSpec, ShouldPanic, TestFn, collect_tests};
use godot::classes::Node;

// Verify both forms of `declare_test_runner!` compile without `use godot::prelude::*;`.
declare_test_runner!();
declare_test_runner!(CustomHecklerRunner);

#[gdtest]
fn sync_no_ctx() {}

#[gdtest(tag = "smoke", tags = ["fast", "unit"], timeout = 2.5)]
fn sync_with_owned_ctx(_ctx: TestContext) -> Result<(), &'static str> {
    Ok(())
}

#[gdtest(scene = "res://dummy.tscn")]
async fn async_with_ref_ctx(_ctx: &TestContext) {}

#[gdtest(should_panic = "expected boom")]
async fn async_with_mut_ref_ctx(_ctx: &mut TestContext) -> Result<(), String> {
    Ok(())
}

#[gdtest]
#[ignore = "not executed in pure rust test"]
#[should_panic]
fn std_attrs_combined() {}

#[gdtest(allow_orphans)]
fn orphan_opt_out_test() {}

// Compile-time API surface check for Phase 2 TestContext and SignalSpy exports.
#[allow(dead_code)]
async fn _compile_check_phase2_apis(ctx: &TestContext) {
    let _loaded: godot::obj::Gd<Node> = ctx.load_scene::<Node>("res://dummy.tscn");
    let _try_loaded: Result<godot::obj::Gd<Node>, String> =
        ctx.try_load_scene::<Node>("res://dummy.tscn");
    let node: godot::obj::Gd<Node> = ctx.instantiate_scene_with::<Node>("res://dummy.tscn", |n| {
        n.set_name("Configured");
    });
    let _try_with: Result<godot::obj::Gd<Node>, String> =
        ctx.try_instantiate_scene_with::<Node>("res://dummy.tscn", |_| {});

    ctx.press_action("jump");
    ctx.press_action_strength("move_right", 0.5);
    ctx.release_action("jump");
    ctx.release_all_actions();
    ctx.tap_action("jump").await;
    ctx.hold_action_physics("move_right", 3).await;
    ctx.hold_action_process("move_left", 2).await;

    let _orphans: i64 = ctx.orphan_node_count();

    let spy: SignalSpy = ctx.watch_signal(&node, "renamed");
    let _reexported_type_check: gd_heckler::SignalSpy = spy;
    let _count: usize = _reexported_type_check.count();
    let _emitted: bool = _reexported_type_check.is_emitted();
    let _all = _reexported_type_check.emissions();
    let _last = _reexported_type_check.last_args();
    _reexported_type_check.clear();
    _reexported_type_check.assert_emitted();
    _reexported_type_check.assert_emitted_once();
    _reexported_type_check.assert_emitted_times(1);
    _reexported_type_check.assert_not_emitted();
    let _next = _reexported_type_check.await_next(5).await;
}

// Compile-time API surface check for v0.2.0 exports and helpers.
#[allow(dead_code)]
async fn _compile_check_v020_apis(ctx: &TestContext) -> Result<(), String> {
    use godot::classes::Node2D;
    use godot::obj::Gd;

    // ColorMode export
    let _color: gd_heckler::ColorMode = gd_heckler::config::ColorMode::Auto;

    // ScopedNode + ctx.scoped
    let raw_node: Gd<Node> = ctx.load_scene::<Node>("res://dummy.tscn");
    let mut scoped: ScopedNode<Node> = ctx.scoped(raw_node);
    let _scoped_reexport: &gd_heckler::ScopedNode<Node> = &scoped;
    scoped.set_name("Scoped");
    let _name = scoped.get_name();
    let _dbg = format!("{scoped:?}");
    let parent: Gd<Node> = scoped.into_inner();
    let _scoped_direct = ScopedNode::new(parent.clone());

    // instantiate_scene_into / instantiate_scene_into_with
    let child: Gd<Node2D> = ctx.instantiate_scene_into::<Node2D>(&parent, "res://child.tscn");
    let _try_child: Result<Gd<Node2D>, String> =
        ctx.try_instantiate_scene_into(&parent, "res://child.tscn");
    let _child_with: Gd<Node2D> =
        ctx.instantiate_scene_into_with::<Node2D>(&parent, "res://child.tscn", |n| {
            n.set_name("ConfiguredChild");
        });
    let _try_child_with: Result<Gd<Node2D>, String> =
        ctx.try_instantiate_scene_into_with(&parent, "res://child.tscn", |_| {});

    // TypedSignalSpy (0-arg, unwrapped 1-arg, &wrapper, and &TypedSignal)
    let spy0: TypedSignalSpy<()> = ctx.watch_typed_signal(child.signals().renamed());
    let _spy0_reexport: &gd_heckler::TypedSignalSpy<()> = &spy0;
    let _spy0_wrapper_ref: TypedSignalSpy<()> = ctx.watch_typed_signal(&child.signals().renamed());
    let _spy0_ref: TypedSignalSpy<()> = ctx.watch_typed_signal(&*child.signals().renamed());
    let spy1: TypedSignalSpy<Gd<Node>> =
        ctx.watch_typed_signal(child.signals().child_entered_tree());
    let _count: usize = spy1.count();
    let _emitted: bool = spy1.is_emitted();
    let _all: Vec<Gd<Node>> = spy1.emissions();
    let _last: Option<Gd<Node>> = spy1.last();
    spy1.clear();
    spy1.assert_emitted();
    spy1.assert_emitted_once();
    spy1.assert_emitted_times(1);
    spy1.assert_not_emitted();
    spy1.assert_last(parent.clone());
    let _next: Result<Gd<Node>, String> = spy1.await_next(5).await;
    let _spy_dbg = format!("{spy1:?}");

    // SignalPayload trait export check (including multi-arg tuple)
    fn _assert_payload<P: gd_heckler::SignalPayload>() {}
    _assert_payload::<()>();
    _assert_payload::<(i64,)>();
    _assert_payload::<(i64, f64)>();
    _assert_payload::<(i64, f64, bool, i32, f32, i16, i8, u8)>();

    // ActionGuard + hold_action + hold_action_until_*
    let guard: ActionGuard = ctx.hold_action("move_right");
    let _guard_reexport: &gd_heckler::ActionGuard = &guard;
    let _guard_dbg = format!("{guard:?}");
    guard.release();
    let guard_str: ActionGuard = ctx.hold_action_strength("move_left", 0.5);
    drop(guard_str);
    ctx.hold_action_until_physics("jump", 5, || true).await?;
    ctx.hold_action_until_process("jump", 5, || true).await?;

    // wait_until_physics! and wait_until_process! macros
    wait_until_physics!(ctx, 10, true)?;
    wait_until_physics!(ctx, 10, true, "extra={}", 42)?;
    wait_until_process!(ctx, 10, true)?;
    wait_until_process!(ctx, 10, true, "extra={}", 99)?;

    Ok(())
}

#[test]
fn wait_until_macros_format_diagnostics_and_eval_max_frames_once() {
    use std::cell::Cell;
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

    struct MockCtx;
    impl MockCtx {
        async fn wait_until_physics<F: FnMut() -> bool>(
            &self,
            _max_frames: usize,
            mut pred: F,
        ) -> Result<(), String> {
            if pred() {
                Ok(())
            } else {
                Err("timeout".to_string())
            }
        }

        async fn wait_until_process<F: FnMut() -> bool>(
            &self,
            _max_frames: usize,
            mut pred: F,
        ) -> Result<(), String> {
            if pred() {
                Ok(())
            } else {
                Err("timeout".to_string())
            }
        }
    }

    fn block_on_ready<F: Future>(fut: F) -> F::Output {
        fn noop(_: *const ()) {}
        fn clone(p: *const ()) -> RawWaker {
            RawWaker::new(p, &VTABLE)
        }
        static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
        let waker = unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) };
        let mut cx = Context::from_waker(&waker);
        let mut fut = std::pin::pin!(fut);
        match Pin::as_mut(&mut fut).poll(&mut cx) {
            Poll::Ready(out) => out,
            Poll::Pending => panic!("MockCtx future must complete immediately"),
        }
    }

    let ctx = MockCtx;
    let eval_count = Cell::new(0usize);
    let next_frames = || {
        eval_count.set(eval_count.get() + 1);
        12usize
    };

    let err_phys =
        block_on_ready(async { wait_until_physics!(ctx, next_frames(), 1 == 2) }).unwrap_err();
    assert_eq!(eval_count.get(), 1);
    assert!(err_phys.contains("condition `1 == 2` not met after 12 physics frame(s) at "));
    assert!(err_phys.contains("macro_compile.rs:"));

    let val = 7;
    let err_phys_msg =
        block_on_ready(async { wait_until_physics!(ctx, next_frames(), val > 10, "val={val}") })
            .unwrap_err();
    assert_eq!(eval_count.get(), 2);
    assert!(
        err_phys_msg.contains("condition `val > 10` not met after 12 physics frame(s) (val=7) at ")
    );

    let err_proc =
        block_on_ready(async { wait_until_process!(ctx, next_frames(), false) }).unwrap_err();
    assert_eq!(eval_count.get(), 3);
    assert!(err_proc.contains("condition `false` not met after 12 process frame(s) at "));

    let err_proc_msg = block_on_ready(async {
        wait_until_process!(ctx, next_frames(), false, "state={}", "idle")
    })
    .unwrap_err();
    assert_eq!(eval_count.get(), 4);
    assert!(
        err_proc_msg
            .contains("condition `false` not met after 12 process frame(s) (state=idle) at ")
    );
}

#[test]
fn registered_gdtests_are_collected_with_expected_metadata() {
    let tests = collect_tests();
    assert_eq!(tests.len(), 6);

    let find = |name: &str| {
        tests
            .iter()
            .copied()
            .find(|t| t.name == name)
            .unwrap_or_else(|| panic!("missing registered test '{name}'"))
    };

    let t1 = find("sync_no_ctx");
    assert!(matches!(t1.func, TestFn::Sync(_)));
    assert_eq!(t1.ignored, IgnoreSpec::No);
    assert_eq!(t1.should_panic, ShouldPanic::No);
    assert!(t1.scene.is_none());
    assert!(t1.timeout_secs.is_none());
    assert!(!t1.allow_orphans);

    let t2 = find("sync_with_owned_ctx");
    assert_eq!(t2.tags, &["smoke", "fast", "unit"]);
    assert_eq!(t2.timeout_secs, Some(2.5));
    assert!(!t2.allow_orphans);

    let t3 = find("async_with_ref_ctx");
    assert!(matches!(t3.func, TestFn::Async(_)));
    assert_eq!(t3.scene, Some("res://dummy.tscn"));
    assert!(!t3.allow_orphans);

    let t4 = find("async_with_mut_ref_ctx");
    assert!(matches!(t4.func, TestFn::Async(_)));
    assert_eq!(
        t4.should_panic,
        ShouldPanic::YesWithMessage("expected boom")
    );
    assert!(!t4.allow_orphans);

    let t5 = find("std_attrs_combined");
    assert_eq!(
        t5.ignored,
        IgnoreSpec::YesWithReason("not executed in pure rust test")
    );
    assert_eq!(t5.should_panic, ShouldPanic::Yes);
    assert!(!t5.allow_orphans);

    let t6 = find("orphan_opt_out_test");
    assert!(matches!(t6.func, TestFn::Sync(_)));
    assert!(t6.allow_orphans);
}
