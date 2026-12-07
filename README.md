# gd-heckler

Modern integration test framework for [`godot-rust` (`gdext`)](https://godot-rust.github.io/) running inside a real Godot engine instance.

Write sync and `async fn` tests with `#[gdtest]`, run them in headless CI or straight from the Godot Editor (F6), and get `cargo test`-style output and exit codes.

## Features

- **Sync and `async fn` tests** running natively on `godot::task` (await signals, physics/process frames, timers, or predicates).
- **Per-test scene isolation:** every test gets a fresh sandbox `Node` that is removed and `queue_free()`'d on teardown, even if the test panics or times out.
- **Familiar Rust test semantics:** `Result<(), E>` return types, `#[should_panic]` / `#[should_panic(expected = "...")]`, and `#[ignore]` / `#[ignore = "reason"]`.
- **Declarative scene loading:** `#[gdtest(scene = "res://...")]` (or `uid://...`) instantiates a scene into the test sandbox before the test runs.
- **Per-test and global timeouts** for async tests (default `10s`, overridable per test or via `--timeout`).
- **CLI filtering & flags** (`--filter`, `--tag`, `--ignored`, `--include-ignored`, `--fail-fast`, `--disallow-focus`, `--quiet`, `--no-quit`) in both headless and windowed runs, plus Inspector defaults for Godot Editor runs.
- **Zero overhead in release builds:** gate `gd-heckler` behind an optional Cargo feature (e.g. `itest`) so test code and the runner node are not compiled into production builds.

## Requirements

- **godot-rust (`godot`)**: `0.5.5+`
- **Godot**: `4.6+`
- **Rust**: `1.94+` (edition 2024)

## Quickstart

### 1. Add `gd-heckler` as an optional dependency

In your GDExtension crate's `Cargo.toml`:

```toml
[features]
itest = ["dep:gd-heckler"]

[dependencies]
godot = "0.5.5"
gd-heckler = { version = "0.1", optional = true }
```

### 2. Declare the test runner in `src/lib.rs`

```rust
use godot::prelude::*;

struct MyExtension;

#[gdextension]
unsafe impl ExtensionLibrary for MyExtension {}

#[cfg(feature = "itest")]
gd_heckler::declare_test_runner!();

#[cfg(feature = "itest")]
mod itests;
```

`declare_test_runner!()` registers a Godot `Node` class named `HecklerRunner` (or a custom name via `declare_test_runner!(MyTestRunner)`). All registered `#[gdtest]` tests execute automatically when `HecklerRunner` enters the scene tree (`_ready()`).

### 3. Create a minimal runner scene

Save `runner.tscn` in your Godot project:

```ini
[gd_scene format=3]

[node name="HecklerRunner" type="HecklerRunner"]
```

### 4. Build and run

Build your GDExtension with the `itest` feature enabled, then launch `runner.tscn` with Godot:

```sh
cargo build --features itest

# Headless run (ideal for CI and terminal workflows)
godot --headless --path path/to/godot_project res://runner.tscn

# Windowed run (useful for rendering / UI / viewport tests)
godot --path path/to/godot_project res://runner.tscn

# Passing gd-heckler CLI arguments (after `--`)
godot --headless --path path/to/godot_project res://runner.tscn -- --filter player --fail-fast
```

You can also open `runner.tscn` in the **Godot Editor** and press **F6** (Run Current Scene). `HecklerRunner` exposes Inspector properties (`filter`, `include_ignored`, `disallow_focus`, `fail_fast`, `quiet`, `no_quit`, `default_timeout_secs`) that act as defaults and can be overridden by CLI arguments.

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

## `TestContext` Overview

| Method | Description |
| --- | --- |
| `root() -> Gd<Node>` | Returns the per-test sandbox `Node` (automatically freed after the test). |
| `tree() -> Gd<SceneTree>` | Returns the active `SceneTree`. |
| `add_child(&node)` | Adds a node as a child of `root()`. |
| `instantiate_scene::<T>(path) -> Gd<T>` | Loads a `PackedScene`, instantiates it as `T`, adds it to `root()`, and returns it (panics on failure). |
| `try_instantiate_scene::<T>(path) -> Result<Gd<T>, String>` | Fallible version of `instantiate_scene`. |
| `scene_root::<T>() -> Gd<T>` | Returns the root of the scene loaded via `#[gdtest(scene = "...")]`, cast to `T`. |
| `try_scene_root::<T>() -> Option<Gd<T>>` | Fallible version of `scene_root`. |
| `get_node::<T>(path) -> Gd<T>` | Looks up a node relative to `scene_root` (if set), falling back to `root()`, cast to `T`. |
| `try_get_node::<T>(path) -> Option<Gd<T>>` | Fallible version of `get_node`. |
| `next_physics_frame().await` | Awaits the next `SceneTree::physics_frame` signal. |
| `physics_frames(count).await` | Awaits `count` consecutive physics frames. |
| `next_process_frame().await` | Awaits the next `SceneTree::process_frame` signal. |
| `process_frames(count).await` | Awaits `count` consecutive process frames. |
| `wait_seconds(secs).await` | Awaits a `SceneTreeTimer` for `secs` seconds. |
| `wait_until_physics(max_frames, predicate).await` | Polls `predicate` immediately and after each physics frame up to `max_frames` times. |
| `wait_until_process(max_frames, predicate).await` | Polls `predicate` immediately and after each process frame up to `max_frames` times. |

## CLI Options & Exit Codes

Pass options to Godot after `--` (Godot exposes them via `OS.get_cmdline_user_args()`):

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
| `--timeout <secs>` / `--timeout=<secs>` | Default timeout in seconds for async tests (default: `10.0`). |
| `--` | Treat all remaining arguments as positional filter patterns. |

### Exit Codes

| Code | Meaning |
| --- | --- |
| `0` | All selected tests passed. |
| `1` | One or more tests failed, or `--disallow-focus` rejected a focused test. |
| `2` | Invalid CLI arguments. |

## CI Tips

- **Ensure GDExtension discovery on fresh checkouts:** Godot only loads `.gdextension` files in headless mode if `.godot/extension_list.cfg` exists (normally generated when opening the project in the Editor). Either commit a minimal `.godot/extension_list.cfg` containing `res://your_ext.gdextension` or run `godot --headless --path <project> --import` once before running tests.
- **Prevent accidental focused tests from shipping:** always pass `--disallow-focus` in CI so a forgotten `#[gdtest(focus)]` fails the build instead of silently skipping the rest of the suite:
  ```sh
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
