# gd-heckler

[![CI](https://github.com/artstar/gd-heckler/actions/workflows/ci.yml/badge.svg)](https://github.com/artstar/gd-heckler/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/gd-heckler.svg)](https://crates.io/crates/gd-heckler)
[![docs.rs](https://img.shields.io/docsrs/gd-heckler)](https://docs.rs/gd-heckler)
[![cargo-heckler](https://img.shields.io/crates/v/cargo-heckler.svg?label=cargo-heckler)](https://crates.io/crates/cargo-heckler)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Modern integration test framework for [`godot-rust` (`gdext`)](https://godot-rust.github.io/) running inside a real Godot engine instance. Write sync and `async fn` tests with `#[gdtest]` and run them in one command with `cargo heckler` (no `.tscn` required), in headless CI, or straight from the Godot Editor (**F6**).

- **Sync & `async fn` tests on `godot::task`:** await physics/process frames, timers, signals, or `wait_until_physics!` / `wait_until_process!` predicates with per-test and global timeouts.
- **Scene isolation, pre-`_ready()` config & `ScopedNode`:** every test runs in a fresh sandbox `Node`; configure `#[export]`/`OnEditor` fields before `_ready()` via `instantiate_scene_with` / `instantiate_scene_into_with`, and guard detached nodes with `ScopedNode`.
- **RAII inputs & `ActionGuard`:** `hold_action`, `hold_action_until_physics`, `tap_action`, and `press_action` always release inputs on drop, teardown, panic, or timeout.
- **Typed & untyped signal spies:** `TypedSignalSpy` (`watch_typed_signal`) decodes `godot-rust` typed signals directly into Rust payloads alongside untyped `SignalSpy` (`watch_signal`), both auto-disconnecting on drop.
- **Automatic orphan leak detection:** leaked nodes fail the test with a per-node class, name, and instance ID delta report (opt out via `#[gdtest(allow_orphans)]` or `--no-orphan-check`).
- **Zero-`.tscn` CLI launcher (`cargo-heckler`):** builds your GDExtension and boots Godot with `cargo test`-style colored output (`--color`), filtering, exit codes, and optional `--suppress-godot-print`.

**Requirements:** `godot = "0.5"`, Godot `4.6+`, Rust `1.94+` (edition 2024).

## Quickstart

### 1. Add `gd-heckler` to `Cargo.toml`

```toml
[features]
itest = ["dep:gd-heckler"]

[dependencies]
godot = "0.5"
gd-heckler = { version = "0.2", optional = true }

# Optional: configure cargo-heckler defaults (otherwise auto-detected)
[package.metadata.heckler]
godot_project = "../godot"
suppress_godot_print = true
```

### 2. Declare the test runner in `src/lib.rs`

```rust
use godot::prelude::*;

struct MyExtension;

#[gdextension]
unsafe impl ExtensionLibrary for MyExtension {}

#[cfg(feature = "itest")]
gd_heckler::declare_test_runner!();
```

`#[gdtest]` registers tests from **any** module in your crate, including inline `#[cfg(feature = "itest")] mod gdtests` blocks placed next to production code with full access to private items.

### 3. Install & run with `cargo-heckler`

```sh
cargo install cargo-heckler

cargo heckler                          # build with --features itest and run headless
cargo heckler --windowed player        # run matching tests in a visible Godot window
cargo heckler --suppress-godot-print   # silence godot_print!() / GDScript print()
cargo heckler init                     # optional: generate runner.tscn for Editor F6
```

Alternatively, you can create `runner.tscn` manually with a single HecklerRunner node
```
[gd_scene format=3]

[node name="HecklerRunner" type="HecklerRunner"]
```
and invoke Godot directly (`godot --headless --path <project> res://runner.tscn -- [FLAGS]`) or open `runner.tscn` in the Godot Editor and press **F6**.

## Example

```rust
#[cfg(feature = "itest")]
mod gdtests {
    use super::Player;
    use gd_heckler::prelude::*;
    
    #[gdtest]
    async fn player_runs_and_stops(ctx: TestContext) -> Result<(), String> {
        let player = ctx.instantiate_scene_with::<Player>("res://scenes/player.tscn", |node| {
            node.set_name("Hero");
        });
        let stopped = ctx.watch_typed_signal(player.signals().stopped());
    
        ctx.hold_action_until_physics("move_right", 60, || player.get_position().x > 64.0).await?;
        wait_until_physics!(ctx, 30, stopped.is_emitted(), "pos={:?}", player.get_position())?;
        stopped.assert_emitted_once();
        Ok(())
    }
}
```

## Documentation

Full guides, tables, and API documentation live on **[docs.rs/gd-heckler](https://docs.rs/gd-heckler)**:

- **TestContext & Scene Helpers** — `#[gdtest(scene = "...")]`, `instantiate_scene*`, `instantiate_scene_into*`, `load_scene`, `get_node`, and frame/timer waits.
- **RAII Input Helpers** — `ActionGuard`, `hold_action*`, `hold_action_until_*`, `tap_action`, and `press_action*`.
- **Typed & Untyped Signal Spies** — `TypedSignalSpy` (`watch_typed_signal`), `SignalSpy` (`watch_signal`), `await_next`, and `assert_*` helpers.
- **ScopedNode & Orphan Leak Detection** — RAII guards for detached nodes and detailed leaked-node delta diagnostics.
- **CLI Flags & Exit Codes** — filtering, `--tag`, `--disallow-focus`, `--fail-fast`, `--color`, `--suppress-godot-print`, `--timeout`, and Inspector defaults.
- **CI Tips** — headless `.godot/extension_list.cfg` setup (`cargo heckler --import`) and blocking stray `#[gdtest(focus)]` attributes.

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
