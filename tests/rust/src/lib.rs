use godot::prelude::*;

struct GdHecklerTestsExtension;

#[gdextension]
unsafe impl ExtensionLibrary for GdHecklerTestsExtension {}

gd_heckler::declare_test_runner!();

mod async_tests;
mod expected_failures;
mod scene_tests;
mod sync_tests;
