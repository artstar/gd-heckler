//! Modern integration test framework for `godot-rust` (`gdext`) with `async`/`await`,
//! per-test scene isolation, panic capture, timeouts, and `cargo test`-style reporting.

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
