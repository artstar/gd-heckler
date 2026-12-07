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
