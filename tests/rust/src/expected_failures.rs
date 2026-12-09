use gd_heckler::prelude::*;
use godot::classes::Node;
use godot::obj::NewAlloc;

#[gdtest(tag = "expected_fail")]
#[ignore = "expected failure test"]
fn expected_sync_assertion_failure() {
    assert_eq!(2 + 2, 5, "math assertion failed intentionally");
}

#[gdtest(tag = "expected_fail")]
#[ignore = "expected failure test"]
async fn expected_async_panic_after_await(ctx: &TestContext) {
    ctx.physics_frames(2).await;
    panic!("async panic after await intentionally");
}

#[gdtest(tag = "expected_fail")]
#[ignore = "expected failure test"]
fn expected_result_err_failure() -> Result<(), String> {
    Err("intentional Result::Err failure".to_string())
}

#[gdtest(tag = "expected_fail", timeout = 0.08)]
#[ignore = "expected failure test"]
async fn expected_async_timeout_failure(ctx: &TestContext) {
    ctx.wait_seconds(5.0).await;
}

#[gdtest(tag = "expected_fail")]
#[ignore = "expected failure test"]
#[should_panic]
fn expected_should_panic_did_not_panic() {
    let _ok = 1 + 1;
}

#[gdtest(tag = "expected_fail")]
#[ignore = "expected failure test"]
#[should_panic(expected = "right")]
fn expected_should_panic_wrong_message() {
    panic!("wrong");
}

#[gdtest(tag = "expected_fail")]
#[ignore = "expected failure test"]
fn leaks_an_orphan_node() {
    let mut leaked = Node::new_alloc();
    leaked.set_name("LeakedOrphan");
}

#[gdtest(allow_orphans, tag = "orphan_opt_out")]
#[ignore = "orphan opt-out test"]
fn leaks_orphan_allowed() {
    let _leaked = Node::new_alloc();
}
