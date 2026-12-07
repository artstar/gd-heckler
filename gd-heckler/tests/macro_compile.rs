use gd_heckler::prelude::*;
use gd_heckler::registry::{IgnoreSpec, ShouldPanic, TestFn, collect_tests};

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

#[test]
fn registered_gdtests_are_collected_with_expected_metadata() {
    let tests = collect_tests();
    assert_eq!(tests.len(), 5);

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

    let t2 = find("sync_with_owned_ctx");
    assert_eq!(t2.tags, &["smoke", "fast", "unit"]);
    assert_eq!(t2.timeout_secs, Some(2.5));

    let t3 = find("async_with_ref_ctx");
    assert!(matches!(t3.func, TestFn::Async(_)));
    assert_eq!(t3.scene, Some("res://dummy.tscn"));

    let t4 = find("async_with_mut_ref_ctx");
    assert!(matches!(t4.func, TestFn::Async(_)));
    assert_eq!(
        t4.should_panic,
        ShouldPanic::YesWithMessage("expected boom")
    );

    let t5 = find("std_attrs_combined");
    assert_eq!(
        t5.ignored,
        IgnoreSpec::YesWithReason("not executed in pure rust test")
    );
    assert_eq!(t5.should_panic, ShouldPanic::Yes);
}
