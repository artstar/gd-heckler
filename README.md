# gd-heckler

Modern integration test framework for [`godot-rust` (`gdext`)](https://godot-rust.github.io/) running inside a real Godot engine instance.

Write sync and `async fn` tests with `#[gdtest]`, run them in one command with `cargo heckler` (no `.tscn` required), in headless CI, or straight from the Godot Editor (F6), and get `cargo test`-style output and exit codes.

## Features

- **Zero-boilerplate CLI launcher (`cargo-heckler`):** builds your GDExtension and runs tests inside Godot with `cargo heckler` — no manual `.tscn` scene file required.
- **Sync and `async fn` tests** running natively on `godot::task` (await signals, physics/process frames, timers, or predicates).
- **Per-test scene isolation & automatic orphan leak detection:** every test gets a fresh sandbox `Node` that is removed and `queue_free()`'d on teardown, and leaked orphan nodes automatically fail the test (opt out per test with `#[gdtest(allow_orphans)]` or globally with `--no-orphan-check`).
- **Declarative & pre-`_ready()` scene loading:** `#[gdtest(scene = "res://...")]` (or `uid://...`) loads scenes automatically, while `instantiate_scene_with` and `load_scene` let you configure `#[export]` / `OnEditor` fields before `_ready()` runs.
- **RAII input simulation:** `press_action`, `press_action_strength`, `tap_action`, and `hold_action_*` track pressed actions and automatically release them on teardown, panic, or timeout.
- **Signal assertions (`SignalSpy`):** `ctx.watch_signal(&obj, "signal_name")` records emissions and arguments, provides `assert_emitted*` / `assert_not_emitted` helpers, supports `await_next(frames)`, and disconnects automatically on drop.
- **Familiar Rust test semantics:** `Result<(), E>` return types, `#[should_panic]` / `#[should_panic(expected = "...")]`, and `#[ignore]` / `#[ignore = "reason"]`.
- **Per-test and global timeouts** for async tests (default `10s`, overridable per test or via `--timeout`).
- **CLI filtering & flags** (`--filter`, `--tag`, `--ignored`, `--include-ignored`, `--fail-fast`, `--disallow-focus`, `--quiet`, `--no-quit`, `--no-orphan-check`) plus Inspector defaults for Godot Editor runs.
- **Zero overhead in release builds:** gate `gd-heckler` behind an optional Cargo feature (e.g. `itest`) so test code and the runner node are not compiled into production builds.

## Requirements

- **godot-rust (`godot`)**: `0.5+`
- **Godot**: `4.6+`
- **Rust**: `1.94+` (edition 2024)

## Quickstart

### 1. Add `gd-heckler` as an optional dependency

In your GDExtension crate's `Cargo.toml`:

```toml
[features]
itest = ["dep:gd-heckler"]

[dependencies]
godot = "0.5"
gd-heckler = { version = "0.1", optional = true }

# Optional: configure cargo-heckler defaults (otherwise auto-detected)
[package.metadata.heckler]
godot_project = "../godot"
```

### 2. Declare the test runner and write tests anywhere

In `src/lib.rs`:

```rust
use godot::prelude::*;

struct MyExtension;

#[gdextension]
unsafe impl ExtensionLibrary for MyExtension {}

#[cfg(feature = "itest")]
gd_heckler::declare_test_runner!();

mod player;
```

`declare_test_runner!()` registers a Godot `Node` class named `HecklerRunner` (or a custom name via `declare_test_runner!(MyTestRunner)`). All registered `#[gdtest]` tests execute automatically when `HecklerRunner` enters the scene tree (`_ready()`).

`#[gdtest]` registers tests from **any** module in your crate — not just a dedicated `itests` directory. Just like standard `#[cfg(test)] mod tests`, you can place `#[cfg(feature = "itest")] mod gdtests` inline inside any mechanic or feature module with full access to private functions and struct fields:

```rust
// src/player.rs
fn compute_dash_impulse(speed: f32) -> f32 {
    speed * 2.5
}

#[cfg(feature = "itest")]
mod gdtests {
    use super::*;
    use gd_heckler::prelude::*;

    #[gdtest]
    fn dash_impulse_scales_speed() {
        assert_eq!(compute_dash_impulse(10.0), 25.0);
    }
}
```

### 3. Build and run with `cargo-heckler` (recommended)

Install the `cargo-heckler` CLI launcher once — no `.tscn` file is needed because it boots `HecklerRunner` via a temporary runner script automatically:

```sh
cargo install cargo-heckler

# Build with `--features itest` (auto-detected) and run all tests headless
cargo heckler

# Run filtered tests in a visible window (useful for rendering / UI / viewport tests)
cargo heckler --windowed player

# Pass runner flags directly (forwarded transparently to gd-heckler)
cargo heckler --tag physics --fail-fast

# Optional: generate a `runner.tscn` in your Godot project for Godot Editor F6 runs
cargo heckler init
```

### Alternative: invoke Godot directly with `runner.tscn`

If you prefer invoking Godot directly (or pressing **F6** in the Godot Editor), create a minimal `runner.tscn` in your Godot project (or generate it with `cargo heckler init`):

```ini
[gd_scene format=3]

[node name="HecklerRunner" type="HecklerRunner"]
```

Then build and run:

```sh
cargo build --features itest

# Headless run
godot --headless --path path/to/godot_project res://runner.tscn

# Windowed run
godot --path path/to/godot_project res://runner.tscn

# Passing gd-heckler CLI arguments (after `--`)
godot --headless --path path/to/godot_project res://runner.tscn -- --filter player --fail-fast
```

When opened in the **Godot Editor** (**F6** / Run Current Scene), `HecklerRunner` exposes Inspector properties (`filter`, `include_ignored`, `disallow_focus`, `fail_fast`, `quiet`, `no_quit`, `default_timeout_secs`, `check_orphans` — default `true`) that act as defaults and can be overridden by CLI arguments.

## Writing Tests (`#[gdtest]`)

`#[gdtest]` supports sync or `async` functions taking `()`, `TestContext`, `&TestContext`, or `&mut TestContext`, and returning `()` or `Result<(), E: Debug>`.

```rust
use gd_heckler::prelude::*;
use godot::classes::{Node, Node2D};
use godot::prelude::*;

// Basic sync test
#[gdtest]
fn adds_node_to_sandbox(ctx: TestContext) {
    let mut node = Node2D::new_alloc();
    node.set_name("Player");
    ctx.add_child(&node);

    let found = ctx.get_node::<Node2D>("Player");
    assert_eq!(found.get_name(), "Player".into());
}

// Async test awaiting physics frames and a condition
#[gdtest]
async fn waits_for_physics(ctx: TestContext) -> Result<(), String> {
    ctx.physics_frames(3).await;
    ctx.wait_until_physics(10, || true).await?;
    Ok(())
}

// Declarative scene instantiation (supports res:// and uid://)
#[gdtest(scene = "res://scenes/player.tscn")]
async fn player_scene_loads(ctx: TestContext) {
    let root = ctx.scene_root::<Node2D>();
    let sprite = ctx.get_node::<Node>("Sprite2D");
    ctx.next_process_frame().await;
    assert!(root.is_inside_tree());
    assert!(sprite.is_inside_tree());
}

// Configure a scene before `_ready()` runs (ideal for `#[export]` / `OnEditor` fields)
#[gdtest]
fn configures_scene_before_ready(ctx: TestContext) {
    let enemy = ctx.instantiate_scene_with::<Node2D>("res://scenes/enemy.tscn", |node| {
        node.set_name("Boss");
    });
    assert_eq!(enemy.get_name(), "Boss".into());

    // Or load detached, inspect/configure manually, then attach to the sandbox:
    let mut detached = ctx.load_scene::<Node2D>("res://scenes/enemy.tscn");
    detached.set_position(Vector2::new(32.0, 0.0));
    ctx.add_child(&detached);
}

// RAII input simulation (always released on teardown, panic, or timeout)
#[gdtest(scene = "res://scenes/player.tscn")]
async fn player_moves_and_jumps(ctx: TestContext) {
    ctx.hold_action_physics("right", 10).await;
    ctx.tap_action("jump").await;
}

// SignalSpy: record, await, and assert signal emissions (auto-disconnects on drop)
#[gdtest(scene = "res://scenes/door.tscn")]
async fn door_emits_opened_signal(ctx: TestContext) -> Result<(), String> {
    let mut door = ctx.scene_root::<Node>();
    let spy = ctx.watch_signal(&door, "opened");

    door.call_deferred("open", &[]);
    let args = spy.await_next(10).await?;
    spy.assert_emitted_once();
    assert!(!args.is_empty());
    Ok(())
}

// Standard #[should_panic] and #[ignore] attributes (must be placed below #[gdtest])
#[gdtest]
#[should_panic(expected = "out of bounds")]
fn panics_as_expected() {
    panic!("index out of bounds");
}

#[gdtest]
#[ignore = "requires multiplayer server"]
fn skipped_until_opted_in() {}

// Tags, focus (runs only focused tests locally), and custom async timeout (seconds)
#[gdtest(tag = "physics", tags = ["slow", "combat"], timeout = 30.0)]
async fn heavy_simulation(ctx: TestContext) {
    ctx.wait_seconds(0.5).await;
}

#[gdtest(focus)]
fn debug_just_this_one() {
    assert_eq!(2 + 2, 4);
}
```

Supported `#[gdtest(...)]` arguments:

| Argument | Description |
| --- | --- |
| `scene = "res://..."` / `"uid://..."` | Instantiates the scene into the test sandbox before running the test. |
| `timeout = <secs>` | Per-test async timeout in seconds (positive float or integer). Overrides `--timeout`. |
| `tag = "..."` | Adds a tag to the test (repeatable). |
| `tags = ["a", "b"]` | Adds multiple tags to the test. |
| `focus` | Runs only focused tests (cannot be combined with `ignore`/`skip`). |
| `ignore` / `skip` or `ignore = "reason"` | Marks the test as ignored (also accepts standard `#[ignore]` below `#[gdtest]`). |
| `should_panic` or `should_panic = "msg"` | Expects a panic, optionally matching a substring (also accepts `#[should_panic]` below `#[gdtest]`). |
| `allow_orphans` | Opts this test out of automatic orphan node leak detection. |

## `TestContext` Overview

| Method | Description |
| --- | --- |
| `root() -> Gd<Node>` | Returns the per-test sandbox `Node` (automatically freed after the test). |
| `tree() -> Gd<SceneTree>` | Returns the active `SceneTree`. |
| `orphan_node_count() -> i64` | Returns Godot's `OBJECT_ORPHAN_NODE_COUNT` performance monitor value. |
| `add_child(&node)` | Adds a node as a child of `root()`. |
| `load_scene::<T>(path) -> Gd<T>` | Loads and instantiates a `PackedScene` as `T` **without** adding it to the tree (panics on failure). |
| `try_load_scene::<T>(path) -> Result<Gd<T>, String>` | Fallible version of `load_scene`. |
| `instantiate_scene::<T>(path) -> Gd<T>` | Loads a `PackedScene`, instantiates it as `T`, adds it to `root()`, and returns it (panics on failure). |
| `try_instantiate_scene::<T>(path) -> Result<Gd<T>, String>` | Fallible version of `instantiate_scene`. |
| `instantiate_scene_with::<T>(path, configure) -> Gd<T>` | Loads a `PackedScene` as `T`, calls `configure(&mut Gd<T>)` before `_ready()`, adds it to `root()`, and returns it (frees node if `configure` panics). |
| `try_instantiate_scene_with::<T>(path, configure) -> Result<Gd<T>, String>` | Fallible version of `instantiate_scene_with`. |
| `scene_root::<T>() -> Gd<T>` | Returns the root of the scene loaded via `#[gdtest(scene = "...")]`, cast to `T`. |
| `try_scene_root::<T>() -> Option<Gd<T>>` | Fallible version of `scene_root`. |
| `get_node::<T>(path) -> Gd<T>` | Looks up a node relative to `scene_root` (if set), falling back to `root()`, cast to `T`. |
| `try_get_node::<T>(path) -> Option<Gd<T>>` | Fallible version of `get_node`. |
| `press_action(action)` | Presses an input action and tracks it for automatic release on teardown. |
| `press_action_strength(action, strength)` | Presses an input action with analog strength (`0.0..=1.0`) and tracks it for release. |
| `release_action(action)` | Releases a tracked input action immediately. |
| `release_all_actions()` | Releases all input actions currently tracked by this `TestContext`. |
| `tap_action(action).await` | Presses `action`, awaits one physics frame, and releases it (RAII-safe on cancel/panic). |
| `hold_action_physics(action, frames).await` | Presses `action`, awaits `frames` physics frames, and releases it (RAII-safe). |
| `hold_action_process(action, frames).await` | Presses `action`, awaits `frames` process frames, and releases it (RAII-safe). |
| `watch_signal(&object, signal) -> SignalSpy` | Connects a `SignalSpy` to `signal` on `object` (auto-disconnects on drop). |
| `next_physics_frame().await` | Awaits the next `SceneTree::physics_frame` signal. |
| `physics_frames(count).await` | Awaits `count` consecutive physics frames. |
| `next_process_frame().await` | Awaits the next `SceneTree::process_frame` signal. |
| `process_frames(count).await` | Awaits `count` consecutive process frames. |
| `wait_seconds(secs).await` | Awaits a `SceneTreeTimer` for `secs` seconds. |
| `wait_until_physics(max_frames, predicate).await -> Result<(), String>` | Polls `predicate` immediately and after each physics frame up to `max_frames` times. |
| `wait_until_process(max_frames, predicate).await -> Result<(), String>` | Polls `predicate` immediately and after each process frame up to `max_frames` times. |

### `SignalSpy` Methods

Returned by `ctx.watch_signal(&object, signal)`:

- **Inspect:** `count() -> usize`, `is_emitted() -> bool`, `emissions() -> Vec<Vec<Variant>>`, `last_args() -> Option<Vec<Variant>>`, `clear()`.
- **Assert:** `assert_emitted()`, `assert_emitted_once()`, `assert_emitted_times(expected)`, `assert_not_emitted()`.
- **Await:** `await_next(max_physics_frames) -> Result<Vec<Variant>, String>` — waits for a new emission after the current count and returns its arguments.

## CLI Options & Exit Codes

### `cargo-heckler` Launcher Options

```sh
cargo heckler [LAUNCHER_OPTIONS] [--] [RUNNER_ARGS / FILTERS...]
cargo heckler init [OPTIONS]
```

| Option / Subcommand | Description |
| --- | --- |
| `init` | Generates `runner.tscn` in the Godot project for Godot Editor F6 runs (accepts `--force`, `--godot-project`, `--runner-class`, `-p/--package`, `--manifest-path`). |
| `--godot-bin <path>` | Path to the Godot executable (priority: `--godot-bin` > `GODOT4_BIN` > `GODOT_BIN` > metadata > `godot`). |
| `--godot-project <dir>` | Path to the Godot project directory containing `project.godot` (auto-detects `../godot`, `./godot`, `./tests/godot`, `.`). |
| `--feature <name>` | Cargo feature to enable during build (auto-enables `itest` if defined in `Cargo.toml`). |
| `--no-feature` | Do not pass `--features` to `cargo build`. |
| `--release` | Build the GDExtension with `--release`. |
| `--no-build` | Skip `cargo build` and launch Godot directly. |
| `--windowed` | Omit `--headless` so tests run in a visible Godot window. |
| `--scene <res://...>` | Run an explicit scene instead of the generated temporary runner script. |
| `--runner-class <name>` | Custom runner class declared via `declare_test_runner!(Name)` (default: `HecklerRunner`). |
| `--import` | Run `godot --headless --path <dir> --import` before executing tests. |
| `--verbose-godot` | Pass `--verbose` to Godot. |
| `-p`, `--package <pkg>` | Workspace package to build (`cargo build -p <pkg>`) and read metadata from. |
| `--manifest-path <path>` | Path to `Cargo.toml` (default: searches upward from current directory). |

Any unrecognized options and positional arguments (or anything after `--`) are forwarded transparently to the in-Godot `gd-heckler` runner.

### Runner CLI Options

When invoking Godot directly, pass runner options after `--` (Godot exposes them via `OS.get_cmdline_user_args()`):

```sh
godot --headless --path godot res://runner.tscn -- [OPTIONS] [FILTER...]
```

| Option | Description |
| --- | --- |
| `<pattern>` / `--filter <pattern>` / `--filter=<pattern>` | Run tests whose full or short name contains any given substring. Repeatable. Overrides Inspector `filter`. |
| `--tag <tag>` / `--tag=<tag>` | Run tests carrying at least one matching tag. Repeatable or comma-separated (e.g. `--tag physics,ai`). |
| `--include-ignored` | Run ignored tests in addition to regular tests. |
| `--ignored` | Run only ignored tests. |
| `--disallow-focus` | Fail the run if any test is marked `#[gdtest(focus)]`. |
| `--fail-fast` | Stop running tests after the first failure. |
| `-q`, `--quiet` | Suppress per-test output lines for passing and ignored tests (still prints failures and summary). |
| `--no-quit` | Do not call `SceneTree::quit()` when the test run finishes. |
| `--no-orphan-check` | Disable automatic orphan node leak checks (Inspector default `check_orphans = true`). |
| `--timeout <secs>` / `--timeout=<secs>` | Default timeout in seconds for async tests (default: `10.0`). |
| `--` | Treat all remaining arguments as positional filter patterns. |

### Exit Codes

| Code | Meaning |
| --- | --- |
| `0` | All selected tests passed. |
| `1` | One or more tests failed, or `--disallow-focus` rejected a focused test. |
| `2` | Invalid CLI arguments. |

## CI Tips

- **Ensure GDExtension discovery on fresh checkouts:** Godot only loads `.gdextension` files in headless mode if `.godot/extension_list.cfg` exists (normally generated when opening the project in the Editor). Either commit a minimal `.godot/extension_list.cfg` containing `res://your_ext.gdextension`, pass `--import` to `cargo heckler --import`, or run `godot --headless --path <project> --import` once before running tests.
- **Prevent accidental focused tests from shipping:** always pass `--disallow-focus` in CI so a forgotten `#[gdtest(focus)]` fails the build instead of silently skipping the rest of the suite:
  ```sh
  cargo heckler --disallow-focus
  # or directly with Godot:
  godot --headless --path godot res://runner.tscn -- --disallow-focus
  ```

## Acknowledgements & Inspiration

`gd-heckler` was built from scratch for `godot-rust` 0.5+, drawing inspiration from several great projects in the Godot + Rust ecosystem:

- [`gd-rehearse`](https://github.com/StatisMike/gd-rehearse) — the pioneer third-party integration testing crate for `godot-rust`, whose concepts (scene-hosted runner, `focus`/`skip`, CLI filtering, headless CI setup) inspired starting this project.
- [`godot-rust/gdext` (`itest`)](https://github.com/godot-rust/gdext/tree/master/itest) — `godot-rust`'s own internal integration test harness.
- [`godot-bevy` (`godot_bevy_test`)](https://github.com/bytemeadow/godot-bevy) — inspiration for the feature-gated `declare_test_runner!()` + `async fn` ergonomics.

## License

Dual-licensed under either of:

- [MIT License](LICENSE-MIT)
- [Apache License, Version 2.0](LICENSE-APACHE)

at your option.
