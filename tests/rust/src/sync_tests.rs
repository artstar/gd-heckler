use std::error::Error;

use gd_heckler::prelude::*;
use godot::classes::Node;
use godot::global::godot_print;
use godot::obj::NewAlloc;

#[gdtest]
fn basic_no_args() {
    let values = [2, 2];
    assert_eq!(values.into_iter().sum::<i32>(), 4);
}

#[gdtest]
fn basic_ref_context(ctx: &TestContext) {
    assert!(ctx.root().is_inside_tree());
}

#[gdtest]
fn basic_owned_context(ctx: TestContext) {
    assert!(ctx.root().is_inside_tree());
}

#[gdtest]
fn basic_mut_ref_context(ctx: &mut TestContext) {
    assert!(ctx.root().is_inside_tree());
}

#[gdtest]
fn result_ok_with_question_mark() -> Result<(), Box<dyn Error>> {
    let parsed: i32 = "42".parse()?;
    assert_eq!(parsed, 42);
    Ok(())
}

#[gdtest]
#[should_panic]
fn should_panic_bare() {
    panic!("intentional panic");
}

#[gdtest]
#[should_panic(expected = "boom")]
fn should_panic_with_expected_attr() {
    panic!("sync kaboom happened");
}

#[gdtest(should_panic = "custom")]
fn should_panic_with_gdtest_arg() {
    panic!("custom failure reason");
}

#[gdtest]
#[ignore]
fn ignored_bare() {
    panic!("ignored_bare should not run by default");
}

#[gdtest]
#[ignore = "not ready"]
fn ignored_with_reason() {
    panic!("ignored_with_reason should not run by default");
}

#[gdtest(skip)]
fn skipped_via_gdtest_arg() {
    panic!("skipped_via_gdtest_arg should not run by default");
}

#[gdtest(tag = "math")]
fn tagged_math_addition() {
    let nums = [10, 15];
    assert_eq!(nums.into_iter().sum::<i32>(), 25);
}

#[gdtest(tags = ["math", "fast"])]
fn tagged_math_and_fast_multiplication() {
    let factors = [6, 7];
    assert_eq!(factors.into_iter().product::<i32>(), 42);
}

#[gdtest]
fn godot_node_creation_and_child_lookup(ctx: &TestContext) {
    let mut child = Node::new_alloc();
    child.set_name("TestChild");
    ctx.add_child(&child);

    assert_eq!(ctx.root().get_child_count(), 1);
    let found = ctx.get_node::<Node>("TestChild");
    assert_eq!(found.get_name().to_string(), "TestChild");
    assert!(found.is_inside_tree());
}

#[gdtest]
fn orphan_node_count_tracks_alloc_and_free(ctx: &TestContext) {
    let base = ctx.orphan_node_count();

    let orphan = Node::new_alloc();
    assert_eq!(
        ctx.orphan_node_count(),
        base + 1,
        "allocating a detached Node should increment orphan_node_count"
    );

    ctx.add_child(&orphan);
    assert_eq!(
        ctx.orphan_node_count(),
        base,
        "attaching the Node to the sandbox should return orphan_node_count to baseline"
    );

    let temp = Node::new_alloc();
    assert_eq!(ctx.orphan_node_count(), base + 1);
    temp.free();
    assert_eq!(
        ctx.orphan_node_count(),
        base,
        "freeing the detached Node should return orphan_node_count to baseline"
    );
}

#[gdtest]
fn prints_noisy_godot_log() {
    godot_print!("GD_HECKLER_NOISY_LOG_MARKER");
}
