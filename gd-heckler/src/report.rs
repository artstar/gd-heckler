use std::ffi::OsStr;
use std::fmt;
use std::io::IsTerminal;
use std::time::Duration;

use godot::classes::{DisplayServer, Engine};
use godot::global::godot_print;
use godot::obj::Singleton;

use crate::config::{ColorMode, RunnerConfig};
use crate::panic::PanicInfo;
use crate::registry::TestCase;

const ANSI_RESET: &str = "\x1b[0m";
const ANSI_GREEN: &str = "\x1b[32m";
const ANSI_BOLD_RED: &str = "\x1b[1;31m";
const ANSI_YELLOW: &str = "\x1b[33m";
const ANSI_DIM: &str = "\x1b[2m";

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
        details: Vec<String>,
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
            Self::OrphanNodes { count, details } => {
                if details.is_empty() {
                    write!(
                        f,
                        "leaked {count} orphan node(s) (use #[gdtest(allow_orphans)] or --no-orphan-check to opt out)"
                    )
                } else {
                    writeln!(f, "leaked {count} orphan node(s):")?;
                    for detail in details {
                        writeln!(f, "  - {detail}")?;
                    }
                    write!(
                        f,
                        "(use #[gdtest(allow_orphans)] or --no-orphan-check to opt out)"
                    )
                }
            }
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
    use_color: bool,
}

impl Reporter {
    pub fn detect(quiet: bool, color: ColorMode) -> Self {
        let display_name = DisplayServer::singleton().get_name().to_string();
        let headless = display_name.eq_ignore_ascii_case("headless");
        let use_color = resolve_color_enabled(headless, color);
        Self {
            headless,
            display_name,
            quiet,
            use_color,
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
        self.line(&format_error_line(msg, self.use_color));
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
            self.line(&paint(
                "NOTE: running ONLY focused tests (#[gdtest(focus)])",
                ANSI_DIM,
                self.use_color,
            ));
        }
        if !config.filters.is_empty() {
            self.line(&paint(
                &format!("filters: {}", config.filters.join(", ")),
                ANSI_DIM,
                self.use_color,
            ));
        }
        if !config.tags.is_empty() {
            self.line(&paint(
                &format!("tags: {}", config.tags.join(", ")),
                ANSI_DIM,
                self.use_color,
            ));
        }

        let noun = if total_selected == 1 { "test" } else { "tests" };
        if filtered_out > 0 {
            let note = paint(
                &format!("({filtered_out} filtered out)"),
                ANSI_DIM,
                self.use_color,
            );
            self.line(&format!("running {total_selected} {noun} {note}"));
        } else {
            self.line(&format!("running {total_selected} {noun}"));
        }
    }

    pub fn print_test_result(&self, result: &TestResult) {
        if self.quiet && !matches!(result.outcome, TestOutcome::Failed(_)) {
            return;
        }
        self.line(&format_test_line(result, self.use_color));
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
        self.line(&format_summary_line(summary, self.use_color));
    }
}

pub(crate) fn resolve_color_enabled(headless: bool, mode: ColorMode) -> bool {
    resolve_color_with_env(
        headless,
        mode,
        std::env::var_os("NO_COLOR").as_deref(),
        std::env::var_os("CLICOLOR_FORCE").as_deref(),
        std::io::stdout().is_terminal(),
    )
}

fn resolve_color_with_env(
    headless: bool,
    mode: ColorMode,
    no_color: Option<&OsStr>,
    clicolor_force: Option<&OsStr>,
    stdout_is_terminal: bool,
) -> bool {
    if !headless {
        return false;
    }
    match mode {
        ColorMode::Always => true,
        ColorMode::Never => false,
        ColorMode::Auto => {
            if no_color.is_some_and(|v| !v.is_empty()) {
                false
            } else if clicolor_force.is_some_and(|v| !v.is_empty() && v != "0") {
                true
            } else {
                stdout_is_terminal
            }
        }
    }
}

fn paint(text: &str, ansi_code: &str, use_color: bool) -> String {
    if use_color {
        format!("{ansi_code}{text}{ANSI_RESET}")
    } else {
        text.to_string()
    }
}

pub(crate) fn format_error_line(msg: &str, use_color: bool) -> String {
    format!(
        "{} {msg}",
        paint("gd-heckler error:", ANSI_BOLD_RED, use_color)
    )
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

pub(crate) fn format_test_line(result: &TestResult, use_color: bool) -> String {
    let name = result.test.full_name();
    match &result.outcome {
        TestOutcome::Passed => {
            let status = paint("ok", ANSI_GREEN, use_color);
            let dur = paint(
                &format!("({})", format_duration(result.duration)),
                ANSI_DIM,
                use_color,
            );
            format!("test {name} ... {status} {dur}")
        }
        TestOutcome::Failed(_) => {
            let status = paint("FAILED", ANSI_BOLD_RED, use_color);
            let dur = paint(
                &format!("({})", format_duration(result.duration)),
                ANSI_DIM,
                use_color,
            );
            format!("test {name} ... {status} {dur}")
        }
        TestOutcome::Ignored(Some(reason)) => {
            let status = paint("ignored", ANSI_YELLOW, use_color);
            let note = paint(&format!("({reason})"), ANSI_DIM, use_color);
            format!("test {name} ... {status} {note}")
        }
        TestOutcome::Ignored(None) => {
            let status = paint("ignored", ANSI_YELLOW, use_color);
            format!("test {name} ... {status}")
        }
    }
}

pub(crate) fn format_summary_line(summary: &RunSummary, use_color: bool) -> String {
    let status = if summary.is_ok() {
        paint("ok", ANSI_GREEN, use_color)
    } else {
        paint("FAILED", ANSI_BOLD_RED, use_color)
    };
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
            format_test_line(&passed, false),
            "test game::player::jumps_high ... ok (12ms)"
        );
        assert_eq!(
            format_test_line(&passed, true),
            "test game::player::jumps_high ... \x1b[32mok\x1b[0m \x1b[2m(12ms)\x1b[0m"
        );

        let failed = TestResult {
            test: &SAMPLE_TEST,
            outcome: TestOutcome::Failed(FailureReason::Timeout(5.0)),
            duration: Duration::from_millis(5010),
        };
        assert_eq!(
            format_test_line(&failed, false),
            "test game::player::jumps_high ... FAILED (5.01s)"
        );
        assert_eq!(
            format_test_line(&failed, true),
            "test game::player::jumps_high ... \x1b[1;31mFAILED\x1b[0m \x1b[2m(5.01s)\x1b[0m"
        );

        let ignored = TestResult {
            test: &SAMPLE_TEST,
            outcome: TestOutcome::Ignored(Some("flaky")),
            duration: Duration::ZERO,
        };
        assert_eq!(
            format_test_line(&ignored, false),
            "test game::player::jumps_high ... ignored (flaky)"
        );
        assert_eq!(
            format_test_line(&ignored, true),
            "test game::player::jumps_high ... \x1b[33mignored\x1b[0m \x1b[2m(flaky)\x1b[0m"
        );
    }

    #[test]
    fn formats_summary_and_error_lines_with_and_without_color() {
        let failed_summary = RunSummary {
            passed: 5,
            failed: 1,
            ignored: 2,
            filtered_out: 3,
            duration: Duration::from_millis(1250),
            failures: Vec::new(),
        };
        assert_eq!(
            format_summary_line(&failed_summary, false),
            "test result: FAILED. 5 passed; 1 failed; 2 ignored; 3 filtered out; finished in 1.25s"
        );
        assert_eq!(
            format_summary_line(&failed_summary, true),
            "test result: \x1b[1;31mFAILED\x1b[0m. 5 passed; 1 failed; 2 ignored; 3 filtered out; finished in 1.25s"
        );

        let ok_summary = RunSummary {
            passed: 3,
            failed: 0,
            ignored: 0,
            filtered_out: 0,
            duration: Duration::from_millis(500),
            failures: Vec::new(),
        };
        assert_eq!(
            format_summary_line(&ok_summary, true),
            "test result: \x1b[32mok\x1b[0m. 3 passed; 0 failed; 0 ignored; 0 filtered out; finished in 0.50s"
        );

        assert_eq!(
            format_error_line("bad flag", false),
            "gd-heckler error: bad flag"
        );
        assert_eq!(
            format_error_line("bad flag", true),
            "\x1b[1;31mgd-heckler error:\x1b[0m bad flag"
        );
    }

    #[test]
    fn resolves_color_mode_and_environment_correctly() {
        // Non-headless (Godot Editor Output panel) never emits ANSI codes.
        assert!(!resolve_color_with_env(
            false,
            ColorMode::Always,
            None,
            Some(OsStr::new("1")),
            true,
        ));
        assert!(!resolve_color_with_env(
            false,
            ColorMode::Auto,
            None,
            None,
            true,
        ));

        // Explicit Always / Never in headless mode.
        assert!(resolve_color_with_env(
            true,
            ColorMode::Always,
            Some(OsStr::new("1")),
            None,
            false,
        ));
        assert!(!resolve_color_with_env(
            true,
            ColorMode::Never,
            None,
            Some(OsStr::new("1")),
            true,
        ));

        // Auto mode: NO_COLOR (non-empty) disables even when TTY / CLICOLOR_FORCE.
        assert!(!resolve_color_with_env(
            true,
            ColorMode::Auto,
            Some(OsStr::new("1")),
            Some(OsStr::new("1")),
            true,
        ));
        // Empty NO_COLOR does not disable (per no-color.org).
        assert!(resolve_color_with_env(
            true,
            ColorMode::Auto,
            Some(OsStr::new("")),
            None,
            true,
        ));
        // CLICOLOR_FORCE != "0" enables even without TTY.
        assert!(resolve_color_with_env(
            true,
            ColorMode::Auto,
            None,
            Some(OsStr::new("1")),
            false,
        ));
        // CLICOLOR_FORCE == "0" falls through to TTY check.
        assert!(!resolve_color_with_env(
            true,
            ColorMode::Auto,
            None,
            Some(OsStr::new("0")),
            false,
        ));
        assert!(resolve_color_with_env(
            true,
            ColorMode::Auto,
            None,
            None,
            true,
        ));
        assert!(!resolve_color_with_env(
            true,
            ColorMode::Auto,
            None,
            None,
            false,
        ));
    }

    #[test]
    fn formats_orphan_nodes_failure_reason() {
        let simple = FailureReason::OrphanNodes {
            count: 3,
            details: Vec::new(),
        };
        assert_eq!(
            simple.to_string(),
            "leaked 3 orphan node(s) (use #[gdtest(allow_orphans)] or --no-orphan-check to opt out)"
        );

        let detailed = FailureReason::OrphanNodes {
            count: 2,
            details: vec![
                "Stage (\"MyStage\", id=123456)".to_string(),
                "Node2D (id=123457)".to_string(),
            ],
        };
        assert_eq!(
            detailed.to_string(),
            "leaked 2 orphan node(s):\n  - Stage (\"MyStage\", id=123456)\n  - Node2D (id=123457)\n(use #[gdtest(allow_orphans)] or --no-orphan-check to opt out)"
        );
    }
}
