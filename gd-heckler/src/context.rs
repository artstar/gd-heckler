use godot::classes::{Node, PackedScene, ResourceLoader, SceneTree};
use godot::obj::{Gd, Inherits, Singleton};

/// Per-test execution context providing an isolated sandbox [`Node`], scene helpers,
/// and async frame/timer utilities.
#[derive(Clone)]
pub struct TestContext {
    root: Gd<Node>,
    scene_root: Option<Gd<Node>>,
}

impl TestContext {
    pub(crate) fn new(root: Gd<Node>, scene_root: Option<Gd<Node>>) -> Self {
        Self { root, scene_root }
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

    /// Adds `node` as a child of the per-test sandbox [`root`](Self::root).
    pub fn add_child<T: Inherits<Node>>(&self, node: &Gd<T>) {
        let mut root = self.root.clone();
        root.add_child(&node.clone().upcast::<Node>());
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
        Self::try_instantiate_scene_into(&self.root, path)
    }

    pub(crate) fn try_instantiate_scene_into<T: Inherits<Node>>(
        parent: &Gd<Node>,
        path: &str,
    ) -> Result<Gd<T>, String> {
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
        let typed = instance.try_cast::<T>().map_err(|_| {
            format!(
                "scene '{path}' root has class '{actual_class}', expected '{}'",
                std::any::type_name::<T>()
            )
        })?;

        let mut parent = parent.clone();
        parent.add_child(&typed.clone().upcast::<Node>());
        Ok(typed)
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
