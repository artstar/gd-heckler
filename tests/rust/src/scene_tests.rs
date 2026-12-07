use gd_heckler::prelude::*;
use godot::classes::{INode2D, Marker2D, Node, Node2D};
use godot::prelude::*;

#[derive(GodotClass)]
#[class(base = Node2D, init)]
pub struct ConfigurableNode {
    base: Base<Node2D>,
    #[export]
    #[init(val = 10)]
    pub initial_value: i32,
    #[init(val = 0)]
    pub observed_in_ready: i32,
}

#[godot_api]
impl INode2D for ConfigurableNode {
    fn ready(&mut self) {
        self.observed_in_ready = self.initial_value;
    }
}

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

#[gdtest]
fn instantiate_scene_with_configures_before_ready(ctx: &TestContext) {
    let node =
        ctx.instantiate_scene_with::<ConfigurableNode>("res://scenes/configurable.tscn", |n| {
            n.bind_mut().initial_value = 99;
        });

    assert!(node.is_inside_tree());
    assert_eq!(node.bind().initial_value, 99);
    assert_eq!(
        node.bind().observed_in_ready,
        99,
        "ConfigurableNode::_ready() must observe pre-configured initial_value"
    );
}

#[gdtest]
fn load_scene_configures_before_add_child(ctx: &TestContext) {
    let mut node = ctx.load_scene::<ConfigurableNode>("res://scenes/configurable.tscn");
    assert!(!node.is_inside_tree());
    assert_eq!(node.bind().initial_value, 10);
    assert_eq!(node.bind().observed_in_ready, 0);

    node.bind_mut().initial_value = 77;
    ctx.add_child(&node);

    assert!(node.is_inside_tree());
    assert_eq!(
        node.bind().observed_in_ready,
        77,
        "ConfigurableNode::_ready() must observe initial_value mutated before add_child"
    );
}

#[gdtest]
#[should_panic(expected = "abort configure")]
fn instantiate_scene_with_panic_frees_orphan_node(ctx: &TestContext) {
    let _node =
        ctx.instantiate_scene_with::<ConfigurableNode>("res://scenes/configurable.tscn", |n| {
            n.bind_mut().initial_value = 123;
            panic!("abort configure");
        });
}
