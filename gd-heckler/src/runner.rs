use std::time::{Duration, Instant};

use godot::classes::performance::Monitor;
use godot::classes::{Node, Os, Performance, SceneTree};
use godot::obj::{Gd, NewAlloc, Singleton};

use crate::config::RunnerConfig;
use crate::context::TestContext;
use crate::future::{CatchUnwindFuture, Either, Select2};
use crate::panic::{PanicCaptureGuard, PanicInfo, catch_sync};
use crate::registry::{ShouldPanic, TestCase, TestFn, collect_tests};
use crate::report::{FailureReason, Reporter, RunSummary, TestOutcome, TestResult};

/// Spawns the `gd-heckler` test runner on Godot's async task runtime.
pub fn start_runner(runner_node: Gd<Node>, base_config: RunnerConfig) {
    godot::task::spawn(async move {
        run_all(runner_node, base_config).await;
    });
}

async fn run_all(mut runner_node: Gd<Node>, mut config: RunnerConfig) {
    let cli_args: Vec<String> = Os::singleton()
        .get_cmdline_user_args()
        .as_slice()
        .iter()
        .map(ToString::to_string)
        .collect();

    if let Err(err) = config.parse_args(&cli_args) {
        let reporter = Reporter::detect(false);
        reporter.print_error(&err);
        if !config.no_quit && runner_node.is_inside_tree() {
            let mut tree = runner_node.get_tree();
            tree.quit_ex().exit_code(2).done();
        }
        return;
    }

    let reporter = Reporter::detect(config.quiet);
    let mut tree = runner_node.get_tree();

    // Wait one physics frame so Godot's SceneTree and PhysicsServer are fully initialized.
    tree.signals().physics_frame().to_future().await;

    let all_tests = collect_tests();

    if config.disallow_focus {
        let focused: Vec<String> = all_tests
            .iter()
            .filter(|t| t.focused)
            .map(|t| format!("{} ({}:{})", t.full_name(), t.file, t.line))
            .collect();
        if !focused.is_empty() {
            reporter.print_error(&format!(
                "focused test(s) found while --disallow-focus is set:\n  {}",
                focused.join("\n  ")
            ));
            quit_if_enabled(&mut tree, &config, 1);
            return;
        }
    }

    let selection = select_tests(&all_tests, &config);
    reporter.print_header(
        selection.tests.len(),
        selection.filtered_out,
        selection.focused_mode,
        &config,
    );

    let run_start = Instant::now();
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut ignored = 0usize;
    let mut failures = Vec::new();

    {
        let _panic_guard = PanicCaptureGuard::install();

        for test in selection.tests {
            if test.is_ignored() && !config.include_ignored && !config.only_ignored {
                ignored += 1;
                let result = TestResult {
                    test,
                    outcome: TestOutcome::Ignored(test.ignore_reason()),
                    duration: Duration::ZERO,
                };
                reporter.print_test_result(&result);
                continue;
            }

            let result = execute_single_test(&mut runner_node, &tree, test, &config).await;
            reporter.print_test_result(&result);

            let is_failed = matches!(result.outcome, TestOutcome::Failed(_));
            match result.outcome {
                TestOutcome::Passed => passed += 1,
                TestOutcome::Failed(_) => {
                    failed += 1;
                    failures.push(result);
                }
                TestOutcome::Ignored(_) => ignored += 1,
            }

            if is_failed && config.fail_fast {
                break;
            }
        }
    }

    let summary = RunSummary {
        passed,
        failed,
        ignored,
        filtered_out: selection.filtered_out,
        duration: run_start.elapsed(),
        failures,
    };

    reporter.print_summary(&summary);

    let exit_code = if summary.is_ok() { 0 } else { 1 };
    quit_if_enabled(&mut tree, &config, exit_code);
}

fn quit_if_enabled(tree: &mut Gd<SceneTree>, config: &RunnerConfig, exit_code: i32) {
    if !config.no_quit {
        tree.quit_ex().exit_code(exit_code).done();
    }
}

async fn execute_single_test(
    runner_node: &mut Gd<Node>,
    tree: &Gd<SceneTree>,
    test: &'static TestCase,
    config: &RunnerConfig,
) -> TestResult {
    let start = Instant::now();
    let check_orphans = config.check_orphans && !test.allow_orphans;
    let orphans_before = if check_orphans {
        orphan_node_count()
    } else {
        0
    };

    let mut sandbox = Node::new_alloc();
    sandbox.set_name(&format!("HecklerSandbox_{}", sanitize_node_name(test.name)));
    runner_node.add_child(&sandbox);

    let scene_root_result = match test.scene {
        Some(path) => match TestContext::try_instantiate_scene_into::<Node>(&sandbox, path) {
            Ok(node) => Ok(Some(node)),
            Err(error) => Err(FailureReason::SceneLoadFailed { path, error }),
        },
        None => Ok(None),
    };

    let mut teardown_ctx: Option<TestContext> = None;

    let outcome = match scene_root_result {
        Err(reason) => TestOutcome::Failed(reason),
        Ok(scene_root) => {
            let ctx = TestContext::new(sandbox.clone(), scene_root);
            teardown_ctx = Some(ctx.clone());
            match test.func {
                TestFn::Sync(func) => {
                    let raw = catch_sync(|| func(ctx));
                    evaluate_outcome(raw, test.should_panic)
                }
                TestFn::Async(func) => {
                    let timeout_secs = test.timeout_secs.unwrap_or(config.default_timeout_secs);
                    match catch_sync(|| func(ctx)) {
                        Err(panic_info) => evaluate_outcome(Err(panic_info), test.should_panic),
                        Ok(fut) => {
                            let mut tree_for_timer = tree.clone();
                            let timeout_fut = async move {
                                let timer = tree_for_timer.create_timer(timeout_secs);
                                timer.signals().timeout().to_future().await;
                            };

                            match Select2::new(CatchUnwindFuture::new(fut), timeout_fut).await {
                                Either::Left(raw) => evaluate_outcome(raw, test.should_panic),
                                Either::Right(()) => {
                                    TestOutcome::Failed(FailureReason::Timeout(timeout_secs))
                                }
                            }
                        }
                    }
                }
            }
        }
    };

    // Always release tracked input actions before tearing down the sandbox.
    if let Some(ctx) = teardown_ctx {
        ctx.teardown();
    }

    // Always tear down the sandbox node and let Godot process queue_free before the next test.
    if sandbox.is_instance_valid() {
        if let Some(mut parent) = sandbox.get_parent() {
            parent.remove_child(&sandbox);
        }
        sandbox.queue_free();
    }
    tree.signals().process_frame().to_future().await;

    let outcome = if matches!(outcome, TestOutcome::Passed) && check_orphans {
        let mut orphans_after = orphan_node_count();
        if orphans_after > orphans_before {
            // Allow one extra idle frame in case a queued child needed another flush pass.
            tree.signals().process_frame().to_future().await;
            orphans_after = orphan_node_count();
        }
        if orphans_after > orphans_before {
            TestOutcome::Failed(FailureReason::OrphanNodes {
                count: orphans_after - orphans_before,
            })
        } else {
            outcome
        }
    } else {
        outcome
    };

    TestResult {
        test,
        outcome,
        duration: start.elapsed(),
    }
}

fn orphan_node_count() -> i64 {
    Performance::singleton().get_monitor(Monitor::OBJECT_ORPHAN_NODE_COUNT) as i64
}

fn sanitize_node_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(crate) struct SelectionResult {
    pub tests: Vec<&'static TestCase>,
    pub filtered_out: usize,
    pub focused_mode: bool,
}

pub(crate) fn select_tests(
    all_tests: &[&'static TestCase],
    config: &RunnerConfig,
) -> SelectionResult {
    let mut matched = Vec::new();
    let mut filtered_out = 0usize;

    for &test in all_tests {
        if !matches_filters(test, &config.filters) || !matches_tags(test, &config.tags) {
            filtered_out += 1;
            continue;
        }
        if config.only_ignored && !test.is_ignored() {
            filtered_out += 1;
            continue;
        }
        matched.push(test);
    }

    let has_focused = !config.disallow_focus && matched.iter().any(|t| t.focused);
    if has_focused {
        let before = matched.len();
        matched.retain(|t| t.focused);
        filtered_out += before - matched.len();
    }

    SelectionResult {
        tests: matched,
        filtered_out,
        focused_mode: has_focused,
    }
}

fn matches_filters(test: &TestCase, filters: &[String]) -> bool {
    if filters.is_empty() {
        return true;
    }
    let full = test.full_name();
    filters
        .iter()
        .any(|f| full.contains(f.as_str()) || test.name.contains(f.as_str()))
}

fn matches_tags(test: &TestCase, tags: &[String]) -> bool {
    if tags.is_empty() {
        return true;
    }
    tags.iter().any(|req| test.tags.contains(&req.as_str()))
}

pub(crate) fn evaluate_outcome(
    raw: Result<Result<(), String>, PanicInfo>,
    should_panic: ShouldPanic,
) -> TestOutcome {
    match should_panic {
        ShouldPanic::No => match raw {
            Ok(Ok(())) => TestOutcome::Passed,
            Ok(Err(msg)) => TestOutcome::Failed(FailureReason::Error(msg)),
            Err(panic_info) => TestOutcome::Failed(FailureReason::Panic(panic_info)),
        },
        ShouldPanic::Yes => match raw {
            Ok(Ok(())) => TestOutcome::Failed(FailureReason::DidNotPanic),
            Ok(Err(msg)) => TestOutcome::Failed(FailureReason::Error(format!(
                "test returned Err({msg}) instead of panicking"
            ))),
            Err(_) => TestOutcome::Passed,
        },
        ShouldPanic::YesWithMessage(expected) => match raw {
            Ok(Ok(())) => TestOutcome::Failed(FailureReason::DidNotPanic),
            Ok(Err(msg)) => TestOutcome::Failed(FailureReason::Error(format!(
                "test returned Err({msg}) instead of panicking with `{expected}`"
            ))),
            Err(panic_info) => {
                if panic_info.message.contains(expected) {
                    TestOutcome::Passed
                } else {
                    TestOutcome::Failed(FailureReason::WrongPanicMessage {
                        expected,
                        actual: panic_info.message,
                    })
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::IgnoreSpec;

    fn dummy(_: TestContext) -> Result<(), String> {
        Ok(())
    }

    static T_NORMAL: TestCase = TestCase {
        name: "player_moves",
        module_path: "game::player",
        file: "src/player.rs",
        line: 10,
        ignored: IgnoreSpec::No,
        focused: false,
        should_panic: ShouldPanic::No,
        scene: None,
        tags: &["physics"],
        timeout_secs: None,
        allow_orphans: false,
        func: TestFn::Sync(dummy),
    };

    static T_FOCUSED: TestCase = TestCase {
        name: "enemy_attacks",
        module_path: "game::enemy",
        file: "src/enemy.rs",
        line: 20,
        ignored: IgnoreSpec::No,
        focused: true,
        should_panic: ShouldPanic::No,
        scene: None,
        tags: &["ai", "slow"],
        timeout_secs: None,
        allow_orphans: false,
        func: TestFn::Sync(dummy),
    };

    static T_IGNORED: TestCase = TestCase {
        name: "flaky_net",
        module_path: "game::net",
        file: "src/net.rs",
        line: 30,
        ignored: IgnoreSpec::YesWithReason("requires server"),
        focused: false,
        should_panic: ShouldPanic::No,
        scene: None,
        tags: &["network"],
        timeout_secs: None,
        allow_orphans: false,
        func: TestFn::Sync(dummy),
    };

    #[test]
    fn select_tests_applies_focus_when_present() {
        let all = [&T_NORMAL, &T_FOCUSED, &T_IGNORED];
        let cfg = RunnerConfig::default();
        let sel = select_tests(&all, &cfg);
        assert!(sel.focused_mode);
        assert_eq!(sel.tests.len(), 1);
        assert_eq!(sel.tests[0].name, "enemy_attacks");
        assert_eq!(sel.filtered_out, 2);
    }

    #[test]
    fn select_tests_filters_by_name_and_tag() {
        let all = [&T_NORMAL, &T_FOCUSED, &T_IGNORED];
        let cfg = RunnerConfig {
            filters: vec!["player".into()],
            ..Default::default()
        };
        let sel = select_tests(&all, &cfg);
        assert!(!sel.focused_mode);
        assert_eq!(sel.tests.len(), 1);
        assert_eq!(sel.tests[0].name, "player_moves");
        assert_eq!(sel.filtered_out, 2);

        let cfg_tag = RunnerConfig {
            tags: vec!["network".into()],
            ..Default::default()
        };
        let sel_tag = select_tests(&all, &cfg_tag);
        assert_eq!(sel_tag.tests.len(), 1);
        assert_eq!(sel_tag.tests[0].name, "flaky_net");
    }

    #[test]
    fn select_tests_only_ignored() {
        let all = [&T_NORMAL, &T_FOCUSED, &T_IGNORED];
        let cfg = RunnerConfig {
            only_ignored: true,
            ..Default::default()
        };
        let sel = select_tests(&all, &cfg);
        assert!(!sel.focused_mode);
        assert_eq!(sel.tests.len(), 1);
        assert_eq!(sel.tests[0].name, "flaky_net");
        assert_eq!(sel.filtered_out, 2);
    }

    #[test]
    fn evaluate_outcome_handles_should_panic_variants() {
        let panic_info = PanicInfo {
            message: "index out of bounds".into(),
            location: None,
        };

        assert_eq!(
            evaluate_outcome(Ok(Ok(())), ShouldPanic::No),
            TestOutcome::Passed
        );
        assert!(matches!(
            evaluate_outcome(Ok(Err("bad".into())), ShouldPanic::No),
            TestOutcome::Failed(FailureReason::Error(_))
        ));
        assert!(matches!(
            evaluate_outcome(Err(panic_info.clone()), ShouldPanic::No),
            TestOutcome::Failed(FailureReason::Panic(_))
        ));

        assert_eq!(
            evaluate_outcome(Ok(Ok(())), ShouldPanic::Yes),
            TestOutcome::Failed(FailureReason::DidNotPanic)
        );
        assert_eq!(
            evaluate_outcome(Err(panic_info.clone()), ShouldPanic::Yes),
            TestOutcome::Passed
        );

        assert_eq!(
            evaluate_outcome(
                Err(panic_info.clone()),
                ShouldPanic::YesWithMessage("out of bounds")
            ),
            TestOutcome::Passed
        );
        assert!(matches!(
            evaluate_outcome(
                Err(panic_info),
                ShouldPanic::YesWithMessage("something else")
            ),
            TestOutcome::Failed(FailureReason::WrongPanicMessage { .. })
        ));
    }
}
