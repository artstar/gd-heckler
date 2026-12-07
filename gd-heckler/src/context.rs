use std::cell::RefCell;
use std::rc::Rc;

use godot::classes::performance::Monitor;
use godot::classes::{Node, Object, PackedScene, Performance, ResourceLoader, SceneTree};
use godot::obj::{Gd, Inherits, Singleton};

use crate::input::{self, ActionGuard, InputTracker};
use crate::signal::SignalSpy;

/// RAII guard that frees an instantiated orphan node if a pre-`_ready()` configurator
/// closure panics before the node is added to the scene tree.
struct FreeOnDrop<T: Inherits<Node>> {
    node: Option<Gd<T>>,
}

impl<T: Inherits<Node>> Drop for FreeOnDrop<T> {
    fn drop(&mut self) {
        if let Some(node) = self.node.take()
            && node.is_instance_valid()
        {
            node.upcast::<Node>().free();
        }
    }
}

/// Per-test execution context providing an isolated sandbox [`Node`], scene helpers,
/// input simulation, signal spying, and async frame/timer utilities.
#[derive(Clone)]
pub struct TestContext {
    root: Gd<Node>,
    scene_root: Option<Gd<Node>>,
    input: Rc<RefCell<InputTracker>>,
}

impl TestContext {
    pub(crate) fn new(root: Gd<Node>, scene_root: Option<Gd<Node>>) -> Self {
        Self {
            root,
            scene_root,
            input: Rc::new(RefCell::new(InputTracker::new())),
        }
    }

    /// Releases any tracked resources (such as pressed input actions) at test teardown.
    pub(crate) fn teardown(&self) {
        self.release_all_actions();
    }

    /// Returns the isolated per-test sandbox [`Node`].
    ///
    /// Any children added to this node are automatically freed when the test finishes.
    pub fn root(&self) -> Gd<Node> {
        self.root.clone()
    }

    /// Returns the active [`SceneTree`].
    pub fn tree(&self) -> Gd<SceneTree> {
        self.root.get_tree()
    }

    /// Returns the current Godot `OBJECT_ORPHAN_NODE_COUNT` performance monitor value.
    pub fn orphan_node_count(&self) -> i64 {
        Performance::singleton().get_monitor(Monitor::OBJECT_ORPHAN_NODE_COUNT) as i64
    }

    /// Adds `node` as a child of the per-test sandbox [`root`](Self::root).
    pub fn add_child<T: Inherits<Node>>(&self, node: &Gd<T>) {
        let mut root = self.root.clone();
        root.add_child(&node.clone().upcast::<Node>());
    }

    /// Loads the [`PackedScene`] at `path`, instantiates it, and casts it to `T`
    /// **without** adding it to the scene tree.
    ///
    /// Useful when `#[export]` or `OnEditor` fields must be configured before `_ready()` runs;
    /// remember to attach the returned node via [`add_child`](Self::add_child) (or use
    /// [`instantiate_scene_with`](Self::instantiate_scene_with)) so it is freed on teardown.
    ///
    /// # Panics
    /// Panics with a descriptive message if the resource cannot be loaded, is not a
    /// [`PackedScene`], fails to instantiate, or cannot be cast to `T`.
    pub fn load_scene<T: Inherits<Node>>(&self, path: &str) -> Gd<T> {
        self.try_load_scene(path)
            .unwrap_or_else(|err| panic!("{err}"))
    }

    /// Fallible version of [`load_scene`](Self::load_scene).
    pub fn try_load_scene<T: Inherits<Node>>(&self, path: &str) -> Result<Gd<T>, String> {
        Self::try_load_scene_internal(path)
    }

    /// Loads the [`PackedScene`] at `path`, instantiates it as `T`, invokes `configure`
    /// **before** adding it to [`root`](Self::root) (i.e. before `_ready()`), then adds it
    /// to the tree and returns it.
    ///
    /// If `configure` panics before the node is added to the tree, the instantiated node is
    /// automatically freed so it does not leak as an orphan.
    ///
    /// # Panics
    /// Panics if loading, instantiation, or casting fails, or if `configure` panics.
    pub fn instantiate_scene_with<T: Inherits<Node>>(
        &self,
        path: &str,
        configure: impl FnOnce(&mut Gd<T>),
    ) -> Gd<T> {
        self.try_instantiate_scene_with(path, configure)
            .unwrap_or_else(|err| panic!("{err}"))
    }

    /// Fallible version of [`instantiate_scene_with`](Self::instantiate_scene_with).
    ///
    /// If `configure` panics before the node is added to the tree, the instantiated node is
    /// automatically freed so it does not leak as an orphan.
    pub fn try_instantiate_scene_with<T: Inherits<Node>>(
        &self,
        path: &str,
        configure: impl FnOnce(&mut Gd<T>),
    ) -> Result<Gd<T>, String> {
        let mut guard = FreeOnDrop {
            node: Some(self.try_load_scene::<T>(path)?),
        };
        configure(
            guard
                .node
                .as_mut()
                .expect("instantiated node must be present before disarm"),
        );
        let node = guard
            .node
            .take()
            .expect("instantiated node must be present before disarm");
        self.add_child(&node);
        Ok(node)
    }

    /// Loads the [`PackedScene`] at `path`, instantiates it as `T`, adds it to
    /// [`root`](Self::root), and returns it.
    ///
    /// # Panics
    /// Panics with a descriptive message if the resource cannot be loaded, is not a
    /// [`PackedScene`], fails to instantiate, or cannot be cast to `T`.
    pub fn instantiate_scene<T: Inherits<Node>>(&self, path: &str) -> Gd<T> {
        self.try_instantiate_scene(path)
            .unwrap_or_else(|err| panic!("{err}"))
    }

    /// Fallible version of [`instantiate_scene`](Self::instantiate_scene).
    pub fn try_instantiate_scene<T: Inherits<Node>>(&self, path: &str) -> Result<Gd<T>, String> {
        let node = self.try_load_scene::<T>(path)?;
        self.add_child(&node);
        Ok(node)
    }

    pub(crate) fn try_instantiate_scene_into<T: Inherits<Node>>(
        parent: &Gd<Node>,
        path: &str,
    ) -> Result<Gd<T>, String> {
        let typed = Self::try_load_scene_internal::<T>(path)?;
        let mut parent = parent.clone();
        parent.add_child(&typed.clone().upcast::<Node>());
        Ok(typed)
    }

    fn try_load_scene_internal<T: Inherits<Node>>(path: &str) -> Result<Gd<T>, String> {
        let mut loader = ResourceLoader::singleton();
        let resource = loader
            .load(path)
            .ok_or_else(|| format!("failed to load scene resource at '{path}'"))?;

        let packed = resource.try_cast::<PackedScene>().map_err(|res| {
            format!(
                "resource at '{path}' is not a PackedScene (got class '{}')",
                res.get_class()
            )
        })?;

        let instance = packed
            .instantiate()
            .ok_or_else(|| format!("PackedScene::instantiate() returned None for '{path}'"))?;

        let actual_class = instance.get_class();
        instance.try_cast::<T>().map_err(|orig| {
            orig.free();
            format!(
                "scene '{path}' root has class '{actual_class}', expected '{}'",
                std::any::type_name::<T>()
            )
        })
    }

    /// Returns the scene root instantiated from `#[gdtest(scene = "...")]`, cast to `T`.
    ///
    /// # Panics
    /// Panics if the test did not specify a `scene = "..."` attribute or if the scene root
    /// cannot be cast to `T`.
    pub fn scene_root<T: Inherits<Node>>(&self) -> Gd<T> {
        let root = self.scene_root.as_ref().unwrap_or_else(|| {
            panic!("TestContext::scene_root() called on a test without #[gdtest(scene = \"...\")]")
        });
        let actual_class = root.get_class();
        root.clone().try_cast::<T>().unwrap_or_else(|_| {
            panic!(
                "TestContext::scene_root() expected '{}', but scene root has class '{actual_class}'",
                std::any::type_name::<T>()
            )
        })
    }

    /// Returns the scene root instantiated from `#[gdtest(scene = "...")]` cast to `T`,
    /// or `None` if no scene attribute was specified or the cast fails.
    pub fn try_scene_root<T: Inherits<Node>>(&self) -> Option<Gd<T>> {
        self.scene_root
            .as_ref()
            .and_then(|root| root.clone().try_cast::<T>().ok())
    }

    /// Looks up a node by relative path and casts it to `T`.
    ///
    /// When `#[gdtest(scene = "...")]` is active, searches relative to the instantiated scene
    /// root first and falls back to [`root`](Self::root).
    ///
    /// # Panics
    /// Panics if no node is found at `path` or if it cannot be cast to `T`.
    pub fn get_node<T: Inherits<Node>>(&self, path: &str) -> Gd<T> {
        self.try_get_node(path).unwrap_or_else(|| {
            panic!(
                "TestContext::get_node() could not find node '{}' of type '{}'",
                path,
                std::any::type_name::<T>()
            )
        })
    }

    /// Fallible version of [`get_node`](Self::get_node).
    pub fn try_get_node<T: Inherits<Node>>(&self, path: &str) -> Option<Gd<T>> {
        if let Some(ref scene_root) = self.scene_root
            && let Some(found) = scene_root.try_get_node_as::<T>(path)
        {
            return Some(found);
        }
        self.root.try_get_node_as::<T>(path)
    }

    /// Connects a [`SignalSpy`] to `signal` on `object` and records all emissions.
    ///
    /// The spy automatically disconnects when dropped.
    ///
    /// # Panics
    /// Panics if `object` is invalid, does not define `signal`, or fails to connect.
    pub fn watch_signal<T: Inherits<Object>>(&self, object: &Gd<T>, signal: &str) -> SignalSpy {
        SignalSpy::new(object, signal, self.tree())
    }

    /// Simulates pressing `action` via `Input::action_press` and tracks it for automatic
    /// release during test teardown.
    pub fn press_action(&self, action: &str) {
        input::press_action(&self.input, action);
    }

    /// Simulates pressing `action` with the given analog `strength` (`0.0..=1.0`) via
    /// `Input::action_press_ex` and tracks it for automatic release during test teardown.
    pub fn press_action_strength(&self, action: &str, strength: f32) {
        input::press_action_strength(&self.input, action, strength);
    }

    /// Simulates releasing `action` via `Input::action_release` and removes it from the
    /// tracked action set.
    pub fn release_action(&self, action: &str) {
        input::release_action(&self.input, action);
    }

    /// Releases all input actions currently tracked as pressed by this test context.
    pub fn release_all_actions(&self) {
        input::release_all(&self.input);
    }

    /// Presses `action`, awaits one physics frame, and releases `action`.
    ///
    /// Guaranteed to release `action` even if the future is dropped/cancelled mid-await.
    pub async fn tap_action(&self, action: &str) {
        let guard = ActionGuard::press(Rc::clone(&self.input), action);
        self.next_physics_frame().await;
        guard.release();
    }

    /// Presses `action`, awaits `frames` physics frames, and releases `action`.
    ///
    /// Guaranteed to release `action` even if the future is dropped/cancelled mid-await.
    pub async fn hold_action_physics(&self, action: &str, frames: usize) {
        let guard = ActionGuard::press(Rc::clone(&self.input), action);
        self.physics_frames(frames).await;
        guard.release();
    }

    /// Presses `action`, awaits `frames` process frames, and releases `action`.
    ///
    /// Guaranteed to release `action` even if the future is dropped/cancelled mid-await.
    pub async fn hold_action_process(&self, action: &str, frames: usize) {
        let guard = ActionGuard::press(Rc::clone(&self.input), action);
        self.process_frames(frames).await;
        guard.release();
    }

    /// Awaits the next `SceneTree::physics_frame` signal.
    pub async fn next_physics_frame(&self) {
        let tree = self.tree();
        tree.signals().physics_frame().to_future().await;
    }

    /// Awaits `count` consecutive physics frames.
    pub async fn physics_frames(&self, count: usize) {
        for _ in 0..count {
            self.next_physics_frame().await;
        }
    }

    /// Awaits the next `SceneTree::process_frame` signal.
    pub async fn next_process_frame(&self) {
        let tree = self.tree();
        tree.signals().process_frame().to_future().await;
    }

    /// Awaits `count` consecutive process frames.
    pub async fn process_frames(&self, count: usize) {
        for _ in 0..count {
            self.next_process_frame().await;
        }
    }

    /// Awaits a `SceneTreeTimer` for `seconds`. Returns immediately if `seconds <= 0.0`.
    pub async fn wait_seconds(&self, seconds: f64) {
        if seconds <= 0.0 {
            return;
        }
        let mut tree = self.tree();
        let timer = tree.create_timer(seconds);
        timer.signals().timeout().to_future().await;
    }

    /// Polls `predicate` immediately and then after each physics frame up to `max_frames` times.
    ///
    /// Returns `Ok(())` as soon as `predicate()` returns `true`, or `Err(String)` if the
    /// condition is still `false` after `max_frames` physics frames.
    pub async fn wait_until_physics<F: FnMut() -> bool>(
        &self,
        max_frames: usize,
        mut predicate: F,
    ) -> Result<(), String> {
        if predicate() {
            return Ok(());
        }
        for _ in 0..max_frames {
            self.next_physics_frame().await;
            if predicate() {
                return Ok(());
            }
        }
        Err(format!(
            "wait_until_physics condition not met after {max_frames} physics frame(s)"
        ))
    }

    /// Polls `predicate` immediately and then after each process frame up to `max_frames` times.
    ///
    /// Returns `Ok(())` as soon as `predicate()` returns `true`, or `Err(String)` if the
    /// condition is still `false` after `max_frames` process frames.
    pub async fn wait_until_process<F: FnMut() -> bool>(
        &self,
        max_frames: usize,
        mut predicate: F,
    ) -> Result<(), String> {
        if predicate() {
            return Ok(());
        }
        for _ in 0..max_frames {
            self.next_process_frame().await;
            if predicate() {
                return Ok(());
            }
        }
        Err(format!(
            "wait_until_process condition not met after {max_frames} process frame(s)"
        ))
    }
}
