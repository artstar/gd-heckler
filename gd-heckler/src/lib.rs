//! Modern integration test framework for `godot-rust` (`gdext`) running inside a real Godot
//! engine instance.
//!
//! Write sync and `async fn` tests with [`#[gdtest]`](macro@gdtest), run them in one command
//! with `cargo heckler` (no `.tscn` required), in headless CI, or straight from the Godot Editor
//! (F6), and get `cargo test`-style output and exit codes.
//!
//! # Features
//!
//! - **Sync and `async fn` tests** running natively on `godot::task` (await signals, physics or
//!   process frames, timers, and polling predicates).
//! - **Per-test scene isolation:** every test receives a fresh sandbox `Node` via
//!   [`TestContext::root`] that is removed and `queue_free()`'d on teardown.
//! - **Pre-`_ready()` scene configuration & declarative loading:** load scenes automatically with
//!   `#[gdtest(scene = "res://...")]` (or `uid://...`), or configure `#[export]` / `OnEditor`
//!   fields before `_ready()` via [`TestContext::instantiate_scene_with`] and
//!   [`TestContext::load_scene`].
//! - **RAII input helpers:** [`TestContext::press_action`], [`TestContext::tap_action`], and
//!   [`TestContext::hold_action_physics`] track pressed actions and guarantee release on teardown,
//!   panic, or timeout.
//! - **Signal spying ([`SignalSpy`]):** [`TestContext::watch_signal`] records emissions and
//!   arguments, supports [`SignalSpy::await_next`] and [`SignalSpy::assert_emitted_once`], and
//!   disconnects automatically on drop.
//! - **Automatic orphan node leak detection:** leaked orphan nodes fail the test automatically
//!   (opt out per test with `#[gdtest(allow_orphans)]` or globally via `--no-orphan-check`).
//! - **Zero-boilerplate CLI launcher (`cargo-heckler`):** builds your GDExtension and runs tests
//!   inside Godot without maintaining a `.tscn` runner scene.
//! - **Zero overhead in release builds:** gate `gd-heckler` behind an optional Cargo feature
//!   (such as `itest`) so test code and the runner node are excluded from production builds.
//!
//! # Requirements
//!
//! - **`godot` (`gdext`)**: `0.5+`
//! - **Godot**: `4.6+`
//! - **Rust**: `1.94+` (edition 2024)
//!
//! # Quickstart
//!
//! ## 1. Add `gd-heckler` as an optional dependency
//!
//! In your GDExtension crate's `Cargo.toml`:
//!
//! ```toml
//! [features]
//! itest = ["dep:gd-heckler"]
//!
//! [dependencies]
//! godot = "0.5"
//! gd-heckler = { version = "0.1", optional = true }
//!
//! # Optional: configure cargo-heckler defaults (otherwise auto-detected)
//! [package.metadata.heckler]
//! godot_project = "../godot"
//! ```
//!
//! ## 2. Declare the test runner and write tests anywhere
//!
//! Invoke [`declare_test_runner!`] once in `src/lib.rs`:
//!
//! ```rust,ignore
//! use godot::prelude::*;
//!
//! struct MyExtension;
//!
//! #[gdextension]
//! unsafe impl ExtensionLibrary for MyExtension {}
//!
//! #[cfg(feature = "itest")]
//! gd_heckler::declare_test_runner!();
//!
//! mod player;
//! ```
//!
//! [`declare_test_runner!`] registers a Godot `Node` class named `HecklerRunner` (or a custom
//! name via `declare_test_runner!(MyTestRunner)`). All registered [`#[gdtest]`](macro@gdtest)
//! functions execute automatically when the runner enters the scene tree (`_ready()`).
//!
//! Tests can live in a central test module **or** inline next to your mechanic modules — just
//! like standard `#[cfg(test)] mod tests`, an inline `#[cfg(feature = "itest")] mod gdtests`
//! block has direct access to private functions and struct fields:
//!
//! ```rust,ignore
//! // src/player.rs
//! fn compute_dash_impulse(speed: f32) -> f32 {
//!     speed * 2.5
//! }
//!
//! #[cfg(feature = "itest")]
//! mod gdtests {
//!     use super::*;
//!     use gd_heckler::prelude::*;
//!
//!     #[gdtest]
//!     fn dash_impulse_scales_speed() {
//!         assert_eq!(compute_dash_impulse(10.0), 25.0);
//!     }
//! }
//! ```
//!
//! ## 3. Run with `cargo-heckler` (no `.tscn` needed)
//!
//! ```sh
//! cargo install cargo-heckler
//!
//! # Builds with `--features itest` (auto-detected) and runs all tests headless
//! cargo heckler
//!
//! # Run filtered tests in a visible window (useful for rendering / UI tests)
//! cargo heckler --windowed player
//!
//! # Forward runner flags directly to gd-heckler
//! cargo heckler --tag physics --fail-fast
//!
//! # Optional: generate `runner.tscn` for Godot Editor F6 runs
//! cargo heckler init
//! ```
//!
//! ## Alternative: Run directly with Godot or the Editor (F6)
//!
//! Create a minimal `runner.tscn` in your Godot project (or generate one via
//! `cargo heckler init`):
//!
//! ```ini
//! [gd_scene format=3]
//!
//! [node name="HecklerRunner" type="HecklerRunner"]
//! ```
//!
//! Build your extension and invoke Godot directly, passing runner flags after `--`:
//!
//! ```sh
//! cargo build --features itest
//! godot --headless --path path/to/godot_project res://runner.tscn -- --filter player --fail-fast
//! ```
//!
//! When opened in the **Godot Editor** (**F6** / Run Current Scene), `HecklerRunner` exposes
//! Inspector properties (`filter`, `include_ignored`, `disallow_focus`, `fail_fast`, `quiet`,
//! `no_quit`, `default_timeout_secs`, `check_orphans`) that serve as defaults and can be
//! overridden from the CLI.
//!
//! # Writing Tests with [`#[gdtest]`](macro@gdtest)
//!
//! [`#[gdtest]`](macro@gdtest) supports sync or `async` functions taking `()`, [`TestContext`],
//! `&TestContext`, or `&mut TestContext`, and returning `()` or `Result<(), E: Debug>`.
//!
//! ## Sync, `async fn`, and `Result<(), E>`
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//! use godot::classes::Node2D;
//! use godot::prelude::*;
//!
//! #[gdtest]
//! fn adds_node_to_sandbox(ctx: TestContext) {
//!     let mut node = Node2D::new_alloc();
//!     node.set_name("Player");
//!     ctx.add_child(&node);
//!
//!     let found = ctx.get_node::<Node2D>("Player");
//!     assert_eq!(found.get_name(), "Player".into());
//! }
//!
//! #[gdtest]
//! async fn waits_for_physics(ctx: TestContext) -> Result<(), String> {
//!     ctx.physics_frames(3).await;
//!     ctx.wait_until_physics(10, || true).await?;
//!     Ok(())
//! }
//! ```
//!
//! ## Declarative & Pre-`_ready()` Scene Configuration
//!
//! Use `#[gdtest(scene = "res://...")]` (or `"uid://..."`) to instantiate a scene into the
//! sandbox automatically and fetch its root with [`TestContext::scene_root`]. When you need to
//! configure `#[export]` or `OnEditor` fields *before* `_ready()` runs, use
//! [`TestContext::instantiate_scene_with`] or [`TestContext::load_scene`]:
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//! use godot::classes::{Node, Node2D};
//! use godot::prelude::*;
//!
//! #[gdtest(scene = "res://scenes/player.tscn")]
//! async fn player_scene_loads(ctx: TestContext) {
//!     let root = ctx.scene_root::<Node2D>();
//!     let sprite = ctx.get_node::<Node>("Sprite2D");
//!     ctx.next_process_frame().await;
//!     assert!(root.is_inside_tree());
//!     assert!(sprite.is_inside_tree());
//! }
//!
//! #[gdtest]
//! fn configures_scene_before_ready(ctx: TestContext) {
//!     let enemy = ctx.instantiate_scene_with::<Node2D>("res://scenes/enemy.tscn", |node| {
//!         node.set_name("Boss");
//!     });
//!     assert_eq!(enemy.get_name(), "Boss".into());
//!
//!     // Or load detached, configure manually, then attach to the sandbox:
//!     let mut detached = ctx.load_scene::<Node2D>("res://scenes/enemy.tscn");
//!     detached.set_position(Vector2::new(32.0, 0.0));
//!     ctx.add_child(&detached);
//! }
//! ```
//!
//! ## RAII Input Simulation
//!
//! Actions pressed via [`TestContext::hold_action_physics`], [`TestContext::tap_action`], or
//! [`TestContext::press_action`] are tracked per test and automatically released on teardown,
//! panic, or cancellation:
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//!
//! #[gdtest(scene = "res://scenes/player.tscn")]
//! async fn player_moves_and_jumps(ctx: TestContext) {
//!     ctx.hold_action_physics("right", 10).await;
//!     ctx.tap_action("jump").await;
//! }
//! ```
//!
//! ## Signal Spying
//!
//! [`TestContext::watch_signal`] attaches a [`SignalSpy`] that records every emission and its
//! `Variant` arguments, supports [`SignalSpy::await_next`] and assertion helpers like
//! [`SignalSpy::assert_emitted_once`], and disconnects automatically when dropped:
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//! use godot::classes::Node;
//!
//! #[gdtest(scene = "res://scenes/door.tscn")]
//! async fn door_emits_opened_signal(ctx: TestContext) -> Result<(), String> {
//!     let mut door = ctx.scene_root::<Node>();
//!     let spy = ctx.watch_signal(&door, "opened");
//!
//!     door.call_deferred("open", &[]);
//!     let args = spy.await_next(10).await?;
//!     spy.assert_emitted_once();
//!     assert!(!args.is_empty());
//!     Ok(())
//! }
//! ```
//!
//! ## Standard Test Attributes, Focus, Tags, Timeouts & Orphans
//!
//! Standard Rust `#[should_panic]` and `#[ignore]` attributes placed below
//! [`#[gdtest]`](macro@gdtest) are recognized automatically alongside `#[gdtest(...)]` options:
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//!
//! #[gdtest]
//! #[should_panic(expected = "out of bounds")]
//! fn panics_as_expected() {
//!     panic!("index out of bounds");
//! }
//!
//! #[gdtest]
//! #[ignore = "requires multiplayer server"]
//! fn skipped_until_opted_in() {}
//!
//! #[gdtest(tag = "physics", tags = ["slow", "combat"], timeout = 30.0)]
//! async fn heavy_simulation(ctx: TestContext) {
//!     ctx.wait_seconds(0.5).await;
//! }
//!
//! #[gdtest(focus)]
//! fn debug_just_this_one() {
//!     assert_eq!(2 + 2, 4);
//! }
//!
//! #[gdtest(allow_orphans)]
//! fn intentionally_detached_node() {
//!     // Opts out of automatic orphan leak detection for this test.
//! }
//! ```
//!
//! ## [`#[gdtest]`](macro@gdtest) Attribute Reference
//!
//! | Argument | Description |
//! | --- | --- |
//! | `scene = "res://..."` / `"uid://..."` | Instantiates the scene into the test sandbox before running the test. |
//! | `timeout = <secs>` | Per-test async timeout in seconds (positive float or integer). Overrides `--timeout`. |
//! | `tag = "..."` | Adds a tag to the test (repeatable). |
//! | `tags = ["a", "b"]` | Adds multiple tags to the test. |
//! | `focus` | Runs only focused tests (cannot be combined with `ignore`/`skip`). |
//! | `ignore` / `skip` or `ignore = "reason"` | Marks the test as ignored (also accepts standard `#[ignore]` below `#[gdtest]`). |
//! | `should_panic` or `should_panic = "msg"` | Expects a panic, optionally matching a substring (also accepts `#[should_panic]` below `#[gdtest]`). |
//! | `allow_orphans` | Opts this test out of automatic orphan node leak detection. |
//!
//! # CLI Options, Runner Flags & Exit Codes
//!
//! Pass runner flags directly to `cargo heckler` (forwarded transparently) or after `--` when
//! invoking Godot directly. See [`RunnerConfig::parse_args`] for programmatic parsing details.
//!
//! | Flag | Description |
//! | --- | --- |
//! | `<pattern>` / `--filter <pattern>` | Run tests whose full or short name contains any given substring (repeatable; overrides Inspector `filter`). |
//! | `--tag <tag>` | Run tests carrying at least one matching tag (repeatable or comma-separated, e.g. `--tag physics,ai`). |
//! | `--ignored` | Run only ignored tests. |
//! | `--include-ignored` | Run ignored tests in addition to regular tests. |
//! | `--disallow-focus` | Fail the run if any test is marked `#[gdtest(focus)]`. |
//! | `--fail-fast` | Stop executing tests after the first failure. |
//! | `--timeout <secs>` | Default per-test timeout in seconds for async tests (default: `10.0`). |
//! | `--no-orphan-check` | Disable automatic orphan node leak detection (enabled by default). |
//! | `-q`, `--quiet` | Suppress per-test output lines for passing and ignored tests (still prints failures and summary). |
//! | `--no-quit` | Keep Godot open after the test run finishes (do not call `SceneTree::quit()`). |
//!
//! ## Exit Codes
//!
//! | Code | Meaning |
//! | --- | --- |
//! | `0` | All selected tests passed. |
//! | `1` | One or more tests failed, or `--disallow-focus` rejected a focused test. |
//! | `2` | Invalid CLI arguments. |
//!
//! ## CI Tips
//!
//! - **GDExtension discovery on fresh checkouts:** Godot only loads `.gdextension` files in
//!   headless mode if `.godot/extension_list.cfg` exists. Commit a minimal
//!   `.godot/extension_list.cfg` containing `res://your_ext.gdextension`, or run
//!   `cargo heckler --import` (or `godot --headless --path <project> --import`) once before
//!   executing tests.
//! - **Block forgotten `focus` attributes:** pass `--disallow-focus` in CI so a stray
//!   `#[gdtest(focus)]` fails the pipeline instead of silently skipping the rest of the suite.
//!
//! # Navigation
//!
//! - [`prelude`] — convenient re-exports (`use gd_heckler::prelude::*;`).
//! - [`gdtest`] — attribute macro for registering sync and async integration tests.
//! - [`declare_test_runner!`] — generates the `HecklerRunner` Godot `Node` class.
//! - [`TestContext`] — per-test sandbox, scene helpers, RAII input simulation, signal spying, and
//!   async frame/timer utilities.
//! - [`SignalSpy`] — records, awaits, and asserts Godot signal emissions.
//! - [`RunnerConfig`] — runtime configuration and CLI flag parser.

pub mod config;
pub mod context;
pub mod future;
pub mod input;
pub mod panic;
pub mod prelude;
pub mod registry;
pub mod report;
pub mod runner;
pub mod signal;

pub use config::RunnerConfig;
pub use context::TestContext;
pub use gd_heckler_macros::gdtest;
pub use signal::SignalSpy;

#[doc(hidden)]
pub mod __private {
    pub use crate::config::RunnerConfig;
    pub use crate::context::TestContext;
    pub use crate::registry::{
        BoxFuture, IgnoreSpec, IntoTestResult, ShouldPanic, TestCase, TestFn,
    };
    pub use crate::runner::start_runner;
    pub use inventory;
}

/// Declares a Godot `Node` class that runs all registered `#[gdtest]` tests on `_ready()`.
///
/// Invoke once in your GDExtension test crate:
/// ```ignore
/// gd_heckler::declare_test_runner!();
/// // or with a custom Godot class name:
/// gd_heckler::declare_test_runner!(MyTestRunner);
/// ```
///
/// Exported Inspector properties act as defaults when running the test scene from the
/// Godot Editor (F6) and can be overridden via CLI user arguments (`godot ... -- --filter ...`).
#[macro_export]
macro_rules! declare_test_runner {
    () => {
        $crate::declare_test_runner!(HecklerRunner);
    };
    ($runner_name:ident) => {
        #[derive(::godot::prelude::GodotClass)]
        #[class(base = Node, init)]
        pub struct $runner_name {
            base: ::godot::obj::Base<::godot::classes::Node>,

            /// Optional substring filter applied when no CLI filter is passed.
            #[export]
            filter: ::godot::builtin::GString,

            /// Run tests marked with `#[ignore]` / `#[gdtest(ignore)]`.
            #[export]
            include_ignored: bool,

            /// Fail the run if any test is marked `#[gdtest(focus)]`.
            #[export]
            disallow_focus: bool,

            /// Stop executing tests after the first failure.
            #[export]
            fail_fast: bool,

            /// Suppress passing/ignored per-test output lines.
            #[export]
            quiet: bool,

            /// Keep Godot open after the test run finishes (useful in the Editor).
            #[export]
            no_quit: bool,

            /// Default per-test async timeout in seconds.
            #[export]
            #[init(val = 10.0)]
            default_timeout_secs: f64,

            /// Fail tests that leak orphan nodes outside the per-test sandbox.
            #[export]
            #[init(val = true)]
            check_orphans: bool,
        }

        #[::godot::prelude::godot_api]
        impl ::godot::classes::INode for $runner_name {
            fn ready(&mut self) {
                use ::godot::obj::WithBaseField as _;

                let filter_str = self.filter.to_string();
                let filters = if filter_str.trim().is_empty() {
                    ::std::vec::Vec::new()
                } else {
                    filter_str
                        .split(',')
                        .map(|s: &str| s.trim())
                        .filter(|s| !s.is_empty())
                        .map(::std::string::ToString::to_string)
                        .collect()
                };

                let timeout =
                    if self.default_timeout_secs.is_finite() && self.default_timeout_secs > 0.0 {
                        self.default_timeout_secs
                    } else {
                        10.0
                    };

                let base_config = $crate::__private::RunnerConfig {
                    filters,
                    tags: ::std::vec::Vec::new(),
                    include_ignored: self.include_ignored,
                    only_ignored: false,
                    disallow_focus: self.disallow_focus,
                    fail_fast: self.fail_fast,
                    quiet: self.quiet,
                    no_quit: self.no_quit,
                    default_timeout_secs: timeout,
                    check_orphans: self.check_orphans,
                };

                let runner_node = self.to_gd().upcast::<::godot::classes::Node>();
                $crate::__private::start_runner(runner_node, base_config);
            }
        }
    };
}
