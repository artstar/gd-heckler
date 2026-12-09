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
//!   process frames, timers, and polling predicates with [`wait_until_physics!`] /
//!   [`wait_until_process!`] diagnostics).
//! - **Per-test scene isolation & [`ScopedNode`]:** every test receives a fresh sandbox `Node`
//!   via [`TestContext::root`] that is removed and `queue_free()`'d on teardown, and detached
//!   nodes can be guarded with [`TestContext::scoped`] so they never leak on panic or early
//!   return.
//! - **Declarative, pre-`_ready()`, and arbitrary-parent scene loading:** load scenes
//!   automatically with `#[gdtest(scene = "res://...")]` (or `uid://...`), configure `#[export]`
//!   or `OnEditor` fields before `_ready()` via [`TestContext::instantiate_scene_with`] /
//!   [`TestContext::load_scene`], or attach directly under any parent node with
//!   [`TestContext::instantiate_scene_into`] and [`TestContext::instantiate_scene_into_with`].
//! - **RAII input helpers & [`ActionGuard`]:** [`TestContext::hold_action`],
//!   [`TestContext::hold_action_strength`], [`TestContext::hold_action_until_physics`],
//!   [`TestContext::hold_action_until_process`], [`TestContext::hold_action_physics`],
//!   [`TestContext::tap_action`], and [`TestContext::press_action`] guarantee input release on
//!   drop, teardown, panic, or timeout.
//! - **Typed and untyped signal spying ([`TypedSignalSpy`] & [`SignalSpy`]):**
//!   [`TestContext::watch_typed_signal`] decodes `godot-rust` typed signals directly into Rust
//!   payloads (with [`TypedSignalSpy::assert_last`] and [`TypedSignalSpy::await_next`]), while
//!   [`TestContext::watch_signal`] records raw `Variant` emissions by name — both disconnect
//!   automatically on drop.
//! - **Automatic orphan node leak detection:** leaked orphan nodes fail the test automatically
//!   with a per-node delta report listing each leaked node's Godot class, name, and instance ID
//!   (opt out per test with `#[gdtest(allow_orphans)]` or globally via `--no-orphan-check`).
//! - **Zero-boilerplate CLI launcher (`cargo-heckler`):** builds your GDExtension and runs tests
//!   inside Godot without maintaining a `.tscn` runner scene, with ANSI-colored terminal output
//!   (`--color`, [`ColorMode`]) and optional `--suppress-godot-print`.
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
//! gd-heckler = { version = "0.2", optional = true }
//!
//! # Optional: configure cargo-heckler defaults (otherwise auto-detected)
//! [package.metadata.heckler]
//! godot_project = "../godot"
//! suppress_godot_print = true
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
//! cargo heckler --tag physics --fail-fast --suppress-godot-print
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
//! `no_quit`, `default_timeout_secs`, `check_orphans`, `suppress_godot_print`) that serve as
//! defaults and can be overridden from the CLI.
//!
//! # Writing Tests with [`#[gdtest]`](macro@gdtest)
//!
//! [`#[gdtest]`](macro@gdtest) supports sync or `async` functions taking `()`, [`TestContext`],
//! `&TestContext`, or `&mut TestContext`, and returning `()` or `Result<(), E: Debug>`.
//!
//! ## Sync, `async fn`, `Result<(), E>`, and Diagnostic Polling Macros
//!
//! Use [`TestContext::wait_until_physics`] / [`TestContext::wait_until_process`] directly, or
//! use [`wait_until_physics!`] and [`wait_until_process!`] to automatically include the
//! stringified condition, frame count, optional formatted context, and `file!():line!()` on
//! timeout:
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
//!     wait_until_physics!(ctx, 10, true)?;
//!     wait_until_process!(ctx, 10, ctx.root().is_inside_tree(), "root={:?}", ctx.root())?;
//!     Ok(())
//! }
//! ```
//!
//! ## Declarative, Pre-`_ready()`, Arbitrary-Parent Scene Loading & [`ScopedNode`]
//!
//! - Use `#[gdtest(scene = "res://...")]` (or `"uid://..."`) to instantiate a scene into the
//!   sandbox automatically and fetch its root with [`TestContext::scene_root`].
//! - Configure `#[export]` or `OnEditor` fields *before* `_ready()` runs with
//!   [`TestContext::instantiate_scene_with`] (or [`TestContext::try_instantiate_scene_with`])
//!   and [`TestContext::load_scene`].
//! - Attach a scene directly under an arbitrary parent node (such as a level container,
//!   `SubViewport`, or `CanvasLayer`) with [`TestContext::instantiate_scene_into`] and
//!   [`TestContext::instantiate_scene_into_with`] (plus fallible
//!   [`TestContext::try_instantiate_scene_into`] and
//!   [`TestContext::try_instantiate_scene_into_with`]).
//! - Wrap detached nodes in [`ScopedNode`] via [`TestContext::scoped`] so they are freed on drop
//!   if an assertion fails or a panic unwinds before attachment.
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
//! fn configures_scenes_and_guards_detached_nodes(ctx: TestContext) {
//!     // Configure before `_ready()` and attach to the sandbox root:
//!     let arena = ctx.instantiate_scene_with::<Node2D>("res://scenes/arena.tscn", |node| {
//!         node.set_name("Arena");
//!     });
//!
//!     // Instantiate directly into an arbitrary parent node (with or without pre-`_ready()` config):
//!     let _prop = ctx.instantiate_scene_into::<Node2D>(&arena, "res://scenes/crate.tscn");
//!     let boss = ctx.instantiate_scene_into_with::<Node2D>(&arena, "res://scenes/enemy.tscn", |n| {
//!         n.set_name("Boss");
//!     });
//!     assert_eq!(boss.get_parent(), Some(arena.clone().upcast::<Node>()));
//!
//!     // Guard a detached node with ScopedNode so it cannot leak on early return or panic:
//!     let mut detached = ctx.scoped(ctx.load_scene::<Node2D>("res://scenes/enemy.tscn"));
//!     detached.set_position(Vector2::new(32.0, 0.0));
//!     ctx.add_child(&*detached); // Once inside the tree, ScopedNode leaves it alone on drop.
//! }
//! ```
//!
//! ## RAII Input Simulation & [`ActionGuard`]
//!
//! All input helpers track pressed actions and guarantee release on drop, teardown, panic, or
//! timeout:
//!
//! - Scoped guards: [`TestContext::hold_action`] and [`TestContext::hold_action_strength`]
//!   return an [`ActionGuard`] that releases the action when dropped (or explicitly via
//!   [`ActionGuard::release`]).
//! - Predicate-driven holds: [`TestContext::hold_action_until_physics`] and
//!   [`TestContext::hold_action_until_process`] hold an action pressed while polling a condition
//!   and release it automatically on success, timeout, or cancellation.
//! - Frame-counted & manual helpers: [`TestContext::hold_action_physics`],
//!   [`TestContext::hold_action_process`], [`TestContext::tap_action`],
//!   [`TestContext::press_action`], and [`TestContext::press_action_strength`].
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//! use godot::classes::Node2D;
//!
//! #[gdtest(scene = "res://scenes/player.tscn")]
//! async fn player_moves_and_jumps(ctx: TestContext) -> Result<(), String> {
//!     let player = ctx.scene_root::<Node2D>();
//!
//!     // Hold "right" until the player crosses x > 64.0 (released automatically either way):
//!     ctx.hold_action_until_physics("right", 60, || player.get_position().x > 64.0).await?;
//!
//!     // Hold an analog action for the duration of a lexical scope using ActionGuard:
//!     {
//!         let _sprint = ctx.hold_action_strength("sprint", 0.75);
//!         ctx.tap_action("jump").await;
//!     }
//!     Ok(())
//! }
//! ```
//!
//! ## Typed & Untyped Signal Spying ([`TypedSignalSpy`] & [`SignalSpy`])
//!
//! - **Typed ([`TypedSignalSpy`]):** [`TestContext::watch_typed_signal`] connects directly to a
//!   `godot-rust` typed signal (such as `node.signals().my_signal()`) and decodes arguments into
//!   Rust types automatically via [`SignalPayload`]:
//!   - 0-argument signals decode to `()` (`TypedSignalSpy<()>`).
//!   - 1-argument signals unwrap directly to `A` (e.g. `TypedSignalSpy<Vector2>` instead of
//!     `TypedSignalSpy<(Vector2,)>`).
//!   - Multi-argument signals (2–8 args) decode to tuples `(A, B, ...)`.
//!   - Provides [`TypedSignalSpy::assert_last`], [`TypedSignalSpy::last`],
//!     [`TypedSignalSpy::emissions`], [`TypedSignalSpy::await_next`], and
//!     [`TypedSignalSpy::assert_emitted_once`] / [`TypedSignalSpy::assert_emitted_times`] /
//!     [`TypedSignalSpy::assert_not_emitted`].
//! - **Untyped ([`SignalSpy`]):** [`TestContext::watch_signal`] connects by string signal name
//!   (ideal for GDScript or dynamic signals), recording raw `Vec<Variant>` payloads with
//!   [`SignalSpy::await_next`] and the same assertion helpers.
//!
//! Both spies disconnect automatically when dropped.
//!
//! ```rust,ignore
//! use gd_heckler::prelude::*;
//! use godot::classes::Node;
//!
//! #[gdtest(scene = "res://scenes/door.tscn")]
//! async fn door_emits_signals(ctx: TestContext) -> Result<(), String> {
//!     let mut door = ctx.scene_root::<Door>();
//!
//!     // Type-safe spy on a Rust #[signal] (single-arg `fn opened(by: GString)` unwraps to GString):
//!     let typed_spy = ctx.watch_typed_signal(door.signals().opened());
//!     // Untyped spy by signal name (works with GDScript or built-in signals too):
//!     let raw_spy = ctx.watch_signal(&door, "opened");
//!
//!     door.call_deferred("open", &["Hero".to_variant()]);
//!     let opener = typed_spy.await_next(10).await?;
//!     typed_spy.assert_emitted_once();
//!     typed_spy.assert_last("Hero".into());
//!     assert_eq!(opener, "Hero".into());
//!     raw_spy.assert_emitted_once();
//!     Ok(())
//! }
//! ```
//!
//! ## Standard Test Attributes, Focus, Tags, Timeouts & Orphan Leak Detection
//!
//! Standard Rust `#[should_panic]` and `#[ignore]` attributes placed below
//! [`#[gdtest]`](macro@gdtest) are recognized automatically alongside `#[gdtest(...)]` options.
//!
//! By default, every test is checked for leaked orphan nodes after sandbox teardown. When a
//! test leaks nodes outside the sandbox, `gd-heckler` diffs Godot's orphan node IDs before and
//! after the test and fails with a detailed report listing each leaked node's class, name, and
//! instance ID (e.g. `Node2D ("LooseEnemy", id=123456789)`). Opt out per test with
//! `#[gdtest(allow_orphans)]` or globally with `--no-orphan-check`.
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
//! | `--color <auto\|always\|never>` | Control ANSI colorization of headless terminal output (see [`ColorMode`]; respects `NO_COLOR` and `CLICOLOR_FORCE` in `auto` mode). |
//! | `--suppress-godot-print` | Silence Godot `godot_print!()` and GDScript `print()` output while tests execute (also configurable via Inspector `suppress_godot_print` or `[package.metadata.heckler]`). |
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
//! - [`ScopedNode`] — RAII guard that frees detached nodes on drop if not added to the tree.
//! - [`ActionGuard`] — RAII guard that holds an input action pressed and releases it on drop.
//! - [`TypedSignalSpy`] — type-safe signal spy decoding `godot-rust` typed signal payloads.
//! - [`SignalSpy`] — untyped signal spy recording raw `Variant` emissions by signal name.
//! - [`wait_until_physics!`] / [`wait_until_process!`] — diagnostic polling macros with
//!   expression, frame count, and source-location reporting on timeout.
//! - [`RunnerConfig`] & [`ColorMode`] — runtime configuration, color settings, and CLI flag
//!   parser.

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

pub use config::{ColorMode, RunnerConfig};
pub use context::{ScopedNode, TestContext};
pub use gd_heckler_macros::gdtest;
pub use input::ActionGuard;
pub use signal::{IntoTypedSignal, SignalPayload, SignalSpy, TypedSignalSpy};

#[doc(hidden)]
pub mod __private {
    pub use crate::config::{ColorMode, RunnerConfig};
    pub use crate::context::TestContext;
    pub use crate::registry::{
        BoxFuture, IgnoreSpec, IntoTestResult, ShouldPanic, TestCase, TestFn,
    };
    pub use crate::runner::start_runner;
    pub use inventory;
}

/// Polls `$cond` across up to `$max_frames` physics frames via [`TestContext::wait_until_physics`],
/// returning a diagnostic `Err(String)` with the stringified condition expression, frame count,
/// optional formatted context, and source location (`file!():line!()`) on timeout.
///
/// # Examples
/// ```rust,ignore
/// wait_until_physics!(ctx, 60, player.get_position().x > 100.0)?;
/// wait_until_physics!(
///     ctx,
///     60,
///     player.get_position().x > 100.0,
///     "pos={:?}",
///     player.get_position()
/// )?;
/// ```
#[macro_export]
macro_rules! wait_until_physics {
    ($ctx:expr, $max_frames:expr, $cond:expr $(,)?) => {{
        let __gd_heckler_max_frames = $max_frames;
        ($ctx)
            .wait_until_physics(__gd_heckler_max_frames, || ($cond))
            .await
            .map_err(|_| {
                ::std::format!(
                    "condition `{}` not met after {} physics frame(s) at {}:{}",
                    ::std::stringify!($cond),
                    __gd_heckler_max_frames,
                    ::std::file!(),
                    ::std::line!(),
                )
            })
    }};
    ($ctx:expr, $max_frames:expr, $cond:expr, $($arg:tt)+) => {{
        let __gd_heckler_max_frames = $max_frames;
        ($ctx)
            .wait_until_physics(__gd_heckler_max_frames, || ($cond))
            .await
            .map_err(|_| {
                ::std::format!(
                    "condition `{}` not met after {} physics frame(s) ({}) at {}:{}",
                    ::std::stringify!($cond),
                    __gd_heckler_max_frames,
                    ::std::format_args!($($arg)+),
                    ::std::file!(),
                    ::std::line!(),
                )
            })
    }};
}

/// Polls `$cond` across up to `$max_frames` process frames via [`TestContext::wait_until_process`],
/// returning a diagnostic `Err(String)` with the stringified condition expression, frame count,
/// optional formatted context, and source location (`file!():line!()`) on timeout.
///
/// # Examples
/// ```rust,ignore
/// wait_until_process!(ctx, 30, label.is_visible())?;
/// wait_until_process!(ctx, 30, label.is_visible(), "text={}", label.get_text())?;
/// ```
#[macro_export]
macro_rules! wait_until_process {
    ($ctx:expr, $max_frames:expr, $cond:expr $(,)?) => {{
        let __gd_heckler_max_frames = $max_frames;
        ($ctx)
            .wait_until_process(__gd_heckler_max_frames, || ($cond))
            .await
            .map_err(|_| {
                ::std::format!(
                    "condition `{}` not met after {} process frame(s) at {}:{}",
                    ::std::stringify!($cond),
                    __gd_heckler_max_frames,
                    ::std::file!(),
                    ::std::line!(),
                )
            })
    }};
    ($ctx:expr, $max_frames:expr, $cond:expr, $($arg:tt)+) => {{
        let __gd_heckler_max_frames = $max_frames;
        ($ctx)
            .wait_until_process(__gd_heckler_max_frames, || ($cond))
            .await
            .map_err(|_| {
                ::std::format!(
                    "condition `{}` not met after {} process frame(s) ({}) at {}:{}",
                    ::std::stringify!($cond),
                    __gd_heckler_max_frames,
                    ::std::format_args!($($arg)+),
                    ::std::file!(),
                    ::std::line!(),
                )
            })
    }};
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

            /// Suppress Godot `godot_print!()` and GDScript `print()` output during test execution.
            #[export]
            suppress_godot_print: bool,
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
                    color: $crate::__private::ColorMode::Auto,
                    suppress_godot_print: self.suppress_godot_print,
                };

                let runner_node = self.to_gd().upcast::<::godot::classes::Node>();
                $crate::__private::start_runner(runner_node, base_config);
            }
        }
    };
}
