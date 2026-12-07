use gd_heckler::prelude::*;
use godot::builtin::Vector2;
use godot::classes::{Marker2D, Node, Node2D};
use godot::obj::NewAlloc;

#[gdtest(scene = "res://scenes/sample.tscn")]
fn scene_attribute_loads_sample(ctx: &TestContext) {
    let root = ctx.scene_root::<Node2D>();
    assert_eq!(root.get_name().to_string(), "SampleRoot");

    let child = ctx.get_node::<Node>("Child");
    assert_eq!(child.get_name().to_string(), "Child");

    let marker_as_node2d = ctx.get_node::<Node2D>("Marker");
    assert_eq!(marker_as_node2d.get_position(), Vector2::new(42.0, 99.0));

    let marker = ctx.get_node::<Marker2D>("Marker");
    assert_eq!(marker.get_position(), Vector2::new(42.0, 99.0));
}

#[gdtest]
fn instantiate_scene_manually(ctx: &TestContext) {
    let scene = ctx.instantiate_scene::<Node2D>("res://scenes/sample.tscn");
    assert_eq!(scene.get_name().to_string(), "SampleRoot");
    assert!(scene.is_inside_tree());

    let marker = scene.get_node_as::<Marker2D>("Marker");
    assert_eq!(marker.get_position(), Vector2::new(42.0, 99.0));
}

#[gdtest]
fn isolation_step_1_adds_leaked_child(ctx: &TestContext) {
    let mut leaked = Node::new_alloc();
    leaked.set_name("LeakedChild");
    ctx.add_child(&leaked);

    assert_eq!(ctx.root().get_child_count(), 1);
    assert!(ctx.try_get_node::<Node>("LeakedChild").is_some());
}

#[gdtest]
fn isolation_step_2_verifies_clean_sandbox(ctx: &TestContext) {
    assert_eq!(
        ctx.root().get_child_count(),
        0,
        "sandbox should have no children left over from the previous test"
    );
    assert!(
        ctx.try_get_node::<Node>("LeakedChild").is_none(),
        "LeakedChild from previous test must not be present"
    );
}
