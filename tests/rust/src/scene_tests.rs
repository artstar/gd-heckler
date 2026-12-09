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

#[gdtest]
fn instantiate_scene_into_attaches_under_parent(ctx: &TestContext) {
    let mut layer = Node2D::new_alloc();
    layer.set_name("Layer");
    ctx.add_child(&layer);

    let scene = ctx.instantiate_scene_into::<Node2D>(&layer, "res://scenes/sample.tscn");
    assert!(scene.is_inside_tree());
    let parent = scene
        .get_parent()
        .expect("instantiated scene should have a parent");
    assert_eq!(parent.instance_id(), layer.instance_id());
}

#[gdtest]
fn instantiate_scene_into_with_configures_before_ready(ctx: &TestContext) {
    let mut layer = Node2D::new_alloc();
    layer.set_name("ConfigLayer");
    ctx.add_child(&layer);

    let node = ctx.instantiate_scene_into_with::<ConfigurableNode>(
        &layer,
        "res://scenes/configurable.tscn",
        |n| {
            n.bind_mut().initial_value = 123;
        },
    );

    assert!(node.is_inside_tree());
    let parent = node
        .get_parent()
        .expect("configured scene should have a parent");
    assert_eq!(parent.instance_id(), layer.instance_id());
    assert_eq!(
        node.bind().observed_in_ready,
        123,
        "ConfigurableNode::_ready() must observe initial_value set in configure closure"
    );
}

#[gdtest]
#[should_panic(expected = "abort into")]
fn instantiate_scene_into_with_panic_frees_orphan_node(ctx: &TestContext) {
    let layer = Node2D::new_alloc();
    ctx.add_child(&layer);

    let _node = ctx.instantiate_scene_into_with::<ConfigurableNode>(
        &layer,
        "res://scenes/configurable.tscn",
        |n| {
            n.bind_mut().initial_value = 456;
            panic!("abort into");
        },
    );
}

#[gdtest]
fn scoped_node_frees_detached_node_on_drop(ctx: &TestContext) {
    let base = ctx.orphan_node_count();
    {
        let mut node = ctx.scoped(Node2D::new_alloc());
        node.set_name("DetachedScoped");
        assert_eq!(ctx.orphan_node_count(), base + 1);
    }
    assert_eq!(
        ctx.orphan_node_count(),
        base,
        "dropping detached ScopedNode must free it with 0 orphans"
    );
}

#[gdtest]
#[should_panic(expected = "detached panic")]
fn scoped_node_frees_detached_node_on_panic(ctx: &TestContext) {
    let _node = ctx.scoped(Node2D::new_alloc());
    panic!("detached panic");
}

#[gdtest]
fn scoped_node_attached_to_tree_is_not_double_freed(ctx: &TestContext) {
    let id = {
        let mut node = ctx.scoped(Node2D::new_alloc());
        node.set_name("AttachedScoped");
        ctx.add_child(&*node);
        node.instance_id()
    };

    let found = ctx.get_node::<Node2D>("AttachedScoped");
    assert_eq!(found.instance_id(), id);
    assert!(found.is_inside_tree());
    assert_eq!(ctx.root().get_child_count(), 1);
}

#[gdtest]
fn scoped_node_into_inner_transfers_ownership_cleanly(ctx: &TestContext) {
    let mut scoped = ctx.scoped(Node2D::new_alloc());
    scoped.set_name("InnerScoped");
    let node = scoped.into_inner();
    ctx.add_child(&node);

    assert!(node.is_inside_tree());
    let found = ctx.get_node::<Node2D>("InnerScoped");
    assert_eq!(found.instance_id(), node.instance_id());
}
