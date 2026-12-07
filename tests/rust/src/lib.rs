use godot::prelude::*;

struct GdHecklerTestsExtension;

#[gdextension]
unsafe impl ExtensionLibrary for GdHecklerTestsExtension {}

gd_heckler::declare_test_runner!();

mod async_tests;
mod expected_failures;
mod input_tests;
mod scene_tests;
mod signal_tests;
mod sync_tests;
