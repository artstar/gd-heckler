//! Procedural macros for [`gd-heckler`](https://docs.rs/gd-heckler), an integration test
//! framework for `godot-rust` (`gdext`).
//!
//! You normally do not need to depend on this crate directly — add `gd-heckler` to your
//! `Cargo.toml` and import [`#[gdtest]`](macro@gdtest) via `gd_heckler::prelude::*` or
//! `gd_heckler::gdtest`.
//!
//! See the [`gd-heckler` documentation](https://docs.rs/gd-heckler) for full setup instructions,
//! examples, and CLI usage.

mod args;
mod expand;

use proc_macro::TokenStream;

/// Marks a sync or async function as a `gd-heckler` Godot integration test.
///
/// # Supported signatures
/// - `fn my_test()` / `async fn my_test()`
/// - `fn my_test(ctx: TestContext)` / `mut ctx: TestContext`
/// - `fn my_test(ctx: &TestContext)`
/// - `fn my_test(ctx: &mut TestContext)`
/// - Any return type implementing `gd_heckler::__private::IntoTestResult` (e.g. `()` or `Result<(), E: Debug>`).
///
/// # Supported attribute arguments
/// - `focus`
/// - `skip` / `ignore` or `skip = "reason"` / `ignore = "reason"`
/// - `should_panic` or `should_panic = "expected"`
/// - `scene = "res://..."` or `scene = "uid://..."`
/// - `tag = "..."` (repeatable) and/or `tags = ["...", "..."]`
/// - `timeout = 5.0` or `timeout = 5` (positive number of seconds)
/// - `allow_orphans` (opt out of orphan node leak detection for this test)
///
/// Standard Rust test attributes (`#[ignore]`, `#[ignore = "reason"]`, `#[should_panic]`,
/// `#[should_panic(expected = "msg")]`) placed below `#[gdtest]` are also recognized and stripped.
#[proc_macro_attribute]
pub fn gdtest(attr: TokenStream, item: TokenStream) -> TokenStream {
    match expand::expand_gdtest(attr.into(), item.into()) {
        Ok(tokens) => tokens.into(),
        Err(err) => err.to_compile_error().into(),
    }
}
