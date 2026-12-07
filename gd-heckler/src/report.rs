use std::fmt;
use std::time::Duration;

use godot::classes::{DisplayServer, Engine};
use godot::global::godot_print;
use godot::obj::Singleton;

use crate::config::RunnerConfig;
use crate::panic::PanicInfo;
use crate::registry::TestCase;

/// Reason why a test failed.
#[derive(Clone, Debug, PartialEq)]
pub enum FailureReason {
    Panic(PanicInfo),
    Error(String),
    Timeout(f64),
    DidNotPanic,
    WrongPanicMessage {
        expected: &'static str,
        actual: String,
    },
    SceneLoadFailed {
        path: &'static str,
        error: String,
    },
    OrphanNodes {
        count: i64,
    },
}

impl fmt::Display for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Panic(info) => write!(f, "{info}"),
            Self::Error(msg) => write!(f, "returned Err: {msg}"),
            Self::Timeout(secs) => write!(f, "timed out after {secs:.2}s"),
            Self::DidNotPanic => write!(f, "note: test did not panic as expected"),
            Self::WrongPanicMessage { expected, actual } => write!(
                f,
                "panic did not contain expected string\n      panic message: `{actual}`\n expected substring: `{expected}`"
            ),
            Self::SceneLoadFailed { path, error } => {
                write!(f, "failed to load #[gdtest(scene = \"{path}\")]: {error}")
            }
            Self::OrphanNodes { count } => write!(
                f,
                "leaked {count} orphan node(s) (use #[gdtest(allow_orphans)] or --no-orphan-check to opt out)"
            ),
        }
    }
}

/// Outcome of a single test case.
#[derive(Clone, Debug, PartialEq)]
pub enum TestOutcome {
    Passed,
    Failed(FailureReason),
    Ignored(Option<&'static str>),
}

/// Recorded execution result for a single test case.
#[derive(Clone, Debug)]
pub struct TestResult {
    pub test: &'static TestCase,
    pub outcome: TestOutcome,
    pub duration: Duration,
}

/// Aggregated statistics for a completed test run.
#[derive(Clone, Debug)]
pub struct RunSummary {
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub filtered_out: usize,
    pub duration: Duration,
    pub failures: Vec<TestResult>,
}

impl RunSummary {
    pub fn is_ok(&self) -> bool {
        self.failed == 0
    }
}

/// Output reporter writing via `println!` in headless mode and `godot_print!` in
/// windowed/editor mode so test logs appear cleanly in both terminals and Godot's Output panel.
pub struct Reporter {
    headless: bool,
    display_name: String,
    quiet: bool,
}

impl Reporter {
    pub fn detect(quiet: bool) -> Self {
        let display_name = DisplayServer::singleton().get_name().to_string();
        let headless = display_name.eq_ignore_ascii_case("headless");
        Self {
            headless,
            display_name,
            quiet,
        }
    }

    pub fn line(&self, msg: &str) {
        if self.headless {
            println!("{msg}");
        } else {
            godot_print!("{msg}");
        }
    }

    pub fn print_error(&self, msg: &str) {
        self.line(&format!("gd-heckler error: {msg}"));
    }

    pub fn print_header(
        &self,
        total_selected: usize,
        filtered_out: usize,
        focused_mode: bool,
        config: &RunnerConfig,
    ) {
        let version = godot_version_string();
        let mode = if self.headless {
            "headless"
        } else {
            self.display_name.as_str()
        };

        self.line("");
        self.line(&format!(
            "gd-heckler v{} | Godot {version} ({mode})",
            env!("CARGO_PKG_VERSION")
        ));

        if focused_mode {
            self.line("NOTE: running ONLY focused tests (#[gdtest(focus)])");
        }
        if !config.filters.is_empty() {
            self.line(&format!("filters: {}", config.filters.join(", ")));
        }
        if !config.tags.is_empty() {
            self.line(&format!("tags: {}", config.tags.join(", ")));
        }

        let noun = if total_selected == 1 { "test" } else { "tests" };
        if filtered_out > 0 {
            self.line(&format!(
                "running {total_selected} {noun} ({filtered_out} filtered out)"
            ));
        } else {
            self.line(&format!("running {total_selected} {noun}"));
        }
    }

    pub fn print_test_result(&self, result: &TestResult) {
        if self.quiet && !matches!(result.outcome, TestOutcome::Failed(_)) {
            return;
        }
        self.line(&format_test_line(result));
    }

    pub fn print_summary(&self, summary: &RunSummary) {
        if !summary.failures.is_empty() {
            self.line("");
            self.line("failures:");
            for failure in &summary.failures {
                self.line("");
                self.line(&format!(
                    "---- {} ({}:{}) ----",
                    failure.test.full_name(),
                    failure.test.file,
                    failure.test.line
                ));
                if let TestOutcome::Failed(ref reason) = failure.outcome {
                    self.line(&format!("{reason}"));
                }
            }
            self.line("");
            self.line("failures:");
            for failure in &summary.failures {
                self.line(&format!("    {}", failure.test.full_name()));
            }
        }

        self.line("");
        self.line(&format_summary_line(summary));
    }
}

fn godot_version_string() -> String {
    let info = Engine::singleton().get_version_info();
    if let Some(val) = info.get("string") {
        val.to_string()
    } else {
        "unknown".to_string()
    }
}

pub(crate) fn format_duration(duration: Duration) -> String {
    let ms = duration.as_millis();
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.2}s", duration.as_secs_f64())
    }
}

pub(crate) fn format_test_line(result: &TestResult) -> String {
    let name = result.test.full_name();
    match &result.outcome {
        TestOutcome::Passed => {
            format!("test {name} ... ok ({})", format_duration(result.duration))
        }
        TestOutcome::Failed(_) => {
            format!(
                "test {name} ... FAILED ({})",
                format_duration(result.duration)
            )
        }
        TestOutcome::Ignored(Some(reason)) => {
            format!("test {name} ... ignored ({reason})")
        }
        TestOutcome::Ignored(None) => {
            format!("test {name} ... ignored")
        }
    }
}

pub(crate) fn format_summary_line(summary: &RunSummary) -> String {
    let status = if summary.is_ok() { "ok" } else { "FAILED" };
    format!(
        "test result: {status}. {} passed; {} failed; {} ignored; {} filtered out; finished in {:.2}s",
        summary.passed,
        summary.failed,
        summary.ignored,
        summary.filtered_out,
        summary.duration.as_secs_f64()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::TestContext;
    use crate::registry::{IgnoreSpec, ShouldPanic, TestFn};

    fn dummy(_: TestContext) -> Result<(), String> {
        Ok(())
    }

    static SAMPLE_TEST: TestCase = TestCase {
        name: "jumps_high",
        module_path: "game::player",
        file: "src/player.rs",
        line: 42,
        ignored: IgnoreSpec::No,
        focused: false,
        should_panic: ShouldPanic::No,
        scene: None,
        tags: &[],
        timeout_secs: None,
        allow_orphans: false,
        func: TestFn::Sync(dummy),
    };

    #[test]
    fn formats_test_lines_cleanly() {
        let passed = TestResult {
            test: &SAMPLE_TEST,
            outcome: TestOutcome::Passed,
            duration: Duration::from_millis(12),
        };
        assert_eq!(
            format_test_line(&passed),
            "test game::player::jumps_high ... ok (12ms)"
        );

        let failed = TestResult {
            test: &SAMPLE_TEST,
            outcome: TestOutcome::Failed(FailureReason::Timeout(5.0)),
            duration: Duration::from_millis(5010),
        };
        assert_eq!(
            format_test_line(&failed),
            "test game::player::jumps_high ... FAILED (5.01s)"
        );

        let ignored = TestResult {
            test: &SAMPLE_TEST,
            outcome: TestOutcome::Ignored(Some("flaky")),
            duration: Duration::ZERO,
        };
        assert_eq!(
            format_test_line(&ignored),
            "test game::player::jumps_high ... ignored (flaky)"
        );
    }

    #[test]
    fn formats_summary_line() {
        let summary = RunSummary {
            passed: 5,
            failed: 1,
            ignored: 2,
            filtered_out: 3,
            duration: Duration::from_millis(1250),
            failures: Vec::new(),
        };
        assert_eq!(
            format_summary_line(&summary),
            "test result: FAILED. 5 passed; 1 failed; 2 ignored; 3 filtered out; finished in 1.25s"
        );
    }

    #[test]
    fn formats_orphan_nodes_failure_reason() {
        let reason = FailureReason::OrphanNodes { count: 3 };
        assert_eq!(
            reason.to_string(),
            "leaked 3 orphan node(s) (use #[gdtest(allow_orphans)] or --no-orphan-check to opt out)"
        );
    }
}
