/// Controls whether ANSI color escape codes are emitted in terminal output.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum ColorMode {
    /// Emit ANSI colors automatically when running headless on a terminal (respecting
    /// `NO_COLOR` and `CLICOLOR_FORCE`), and never in windowed/editor mode.
    #[default]
    Auto,
    /// Always emit ANSI colors when running headless.
    Always,
    /// Never emit ANSI colors.
    Never,
}

/// Runtime configuration controlling test selection, timeouts, and output behavior.
#[derive(Clone, Debug, PartialEq)]
pub struct RunnerConfig {
    /// Substring filters matched against each test's full name or short name.
    /// If empty, all tests match.
    pub filters: Vec<String>,
    /// Tag filters. If non-empty, a test must carry at least one matching tag.
    pub tags: Vec<String>,
    /// Run ignored tests in addition to non-ignored tests (`--include-ignored`).
    pub include_ignored: bool,
    /// Run only ignored tests (`--ignored`).
    pub only_ignored: bool,
    /// Fail the run if any test is marked `focus` (`--disallow-focus`).
    pub disallow_focus: bool,
    /// Abort immediately after the first failing test (`--fail-fast`).
    pub fail_fast: bool,
    /// Suppress per-test passing/ignored output lines (`--quiet` / `-q`).
    pub quiet: bool,
    /// Do not call `SceneTree::quit` when the test run finishes (`--no-quit`).
    pub no_quit: bool,
    /// Default per-test timeout in seconds for async tests (`--timeout <secs>`).
    pub default_timeout_secs: f64,
    /// Fail tests that leak orphan nodes outside the per-test sandbox (`--no-orphan-check` disables).
    pub check_orphans: bool,
    /// Controls ANSI colorization of headless terminal output (`--color <auto|always|never>`).
    pub color: ColorMode,
    /// Suppress Godot `godot_print!()` / GDScript `print()` output during test execution
    /// (`--suppress-godot-print`).
    pub suppress_godot_print: bool,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self {
            filters: Vec::new(),
            tags: Vec::new(),
            include_ignored: false,
            only_ignored: false,
            disallow_focus: false,
            fail_fast: false,
            quiet: false,
            no_quit: false,
            default_timeout_secs: 10.0,
            check_orphans: true,
            color: ColorMode::Auto,
            suppress_godot_print: false,
        }
    }
}

impl RunnerConfig {
    /// Applies CLI arguments (such as those returned by `Os::get_cmdline_user_args`)
    /// on top of this configuration.
    ///
    /// Supported options:
    /// - Positional args or `--filter <pattern>` / `--filter=<pattern>`
    /// - `--tag <tag>` / `--tag=<tag>` (repeatable or comma-separated)
    /// - `--include-ignored`
    /// - `--ignored`
    /// - `--disallow-focus`
    /// - `--fail-fast`
    /// - `--quiet` / `-q`
    /// - `--no-quit`
    /// - `--no-orphan-check`
    /// - `--timeout <secs>` / `--timeout=<secs>`
    /// - `--color <auto|always|never>` / `--color=<auto|always|never>`
    /// - `--suppress-godot-print`
    pub fn parse_args(&mut self, args: &[String]) -> Result<(), String> {
        let mut cli_filters: Vec<String> = Vec::new();
        let mut cli_tags: Vec<String> = Vec::new();
        let mut positional_only = false;

        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            if positional_only {
                cli_filters.push(arg.to_string());
                i += 1;
                continue;
            }

            if arg == "--" {
                positional_only = true;
                i += 1;
                continue;
            }

            if let Some(val) = arg.strip_prefix("--filter=") {
                if val.is_empty() {
                    return Err("--filter requires a non-empty value".to_string());
                }
                cli_filters.push(val.to_string());
                i += 1;
            } else if arg == "--filter" {
                let val = next_value(args, &mut i, "--filter")?;
                cli_filters.push(val.to_string());
                i += 1;
            } else if let Some(val) = arg.strip_prefix("--tag=") {
                push_tags(&mut cli_tags, val)?;
                i += 1;
            } else if arg == "--tag" {
                let val = next_value(args, &mut i, "--tag")?;
                push_tags(&mut cli_tags, val)?;
                i += 1;
            } else if let Some(val) = arg.strip_prefix("--timeout=") {
                self.default_timeout_secs = parse_timeout(val)?;
                i += 1;
            } else if arg == "--timeout" {
                let val = next_value(args, &mut i, "--timeout")?;
                self.default_timeout_secs = parse_timeout(val)?;
                i += 1;
            } else if let Some(val) = arg.strip_prefix("--color=") {
                self.color = parse_color_mode(val)?;
                i += 1;
            } else if arg == "--color" {
                let val = next_value(args, &mut i, "--color")?;
                self.color = parse_color_mode(val)?;
                i += 1;
            } else if arg == "--include-ignored" {
                self.include_ignored = true;
                i += 1;
            } else if arg == "--ignored" {
                self.only_ignored = true;
                i += 1;
            } else if arg == "--disallow-focus" {
                self.disallow_focus = true;
                i += 1;
            } else if arg == "--fail-fast" {
                self.fail_fast = true;
                i += 1;
            } else if arg == "--quiet" || arg == "-q" {
                self.quiet = true;
                i += 1;
            } else if arg == "--no-quit" {
                self.no_quit = true;
                i += 1;
            } else if arg == "--no-orphan-check" {
                self.check_orphans = false;
                i += 1;
            } else if arg == "--suppress-godot-print" {
                self.suppress_godot_print = true;
                i += 1;
            } else if arg.starts_with('-') {
                return Err(format!("unknown option: {arg}"));
            } else {
                cli_filters.push(arg.to_string());
                i += 1;
            }
        }

        if !cli_filters.is_empty() {
            self.filters = cli_filters;
        }
        if !cli_tags.is_empty() {
            self.tags = cli_tags;
        }

        Ok(())
    }
}

fn next_value<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    if *i + 1 >= args.len() {
        return Err(format!("{flag} requires a value"));
    }
    *i += 1;
    Ok(args[*i].as_str())
}

fn push_tags(target: &mut Vec<String>, raw: &str) -> Result<(), String> {
    let mut added = false;
    for part in raw.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            target.push(trimmed.to_string());
            added = true;
        }
    }
    if !added {
        return Err("--tag requires a non-empty value".to_string());
    }
    Ok(())
}

fn parse_timeout(raw: &str) -> Result<f64, String> {
    let secs: f64 = raw
        .parse()
        .map_err(|_| format!("invalid --timeout value '{raw}': expected a positive number"))?;
    if !secs.is_finite() || secs <= 0.0 {
        return Err(format!(
            "invalid --timeout value '{raw}': must be a finite number greater than 0"
        ));
    }
    Ok(secs)
}

fn parse_color_mode(raw: &str) -> Result<ColorMode, String> {
    match raw {
        "auto" => Ok(ColorMode::Auto),
        "always" => Ok(ColorMode::Always),
        "never" => Ok(ColorMode::Never),
        _ => Err(format!(
            "invalid --color value '{raw}': expected 'auto', 'always', or 'never'"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn default_config_values() {
        let cfg = RunnerConfig::default();
        assert!(cfg.filters.is_empty());
        assert!(cfg.tags.is_empty());
        assert!(!cfg.include_ignored);
        assert!(!cfg.only_ignored);
        assert!(!cfg.disallow_focus);
        assert!(!cfg.fail_fast);
        assert!(!cfg.quiet);
        assert!(!cfg.no_quit);
        assert_eq!(cfg.default_timeout_secs, 10.0);
        assert!(cfg.check_orphans);
        assert_eq!(cfg.color, ColorMode::Auto);
        assert!(!cfg.suppress_godot_print);
    }

    #[test]
    fn parses_all_flags_and_positional_filters() {
        let mut cfg = RunnerConfig::default();
        let args = to_strings(&[
            "player",
            "--filter=physics",
            "--filter",
            "enemy",
            "--tag",
            "slow,integration",
            "--tag=smoke",
            "--include-ignored",
            "--ignored",
            "--disallow-focus",
            "--fail-fast",
            "-q",
            "--no-quit",
            "--no-orphan-check",
            "--suppress-godot-print",
            "--color",
            "always",
            "--timeout",
            "25.5",
        ]);
        cfg.parse_args(&args).unwrap();
        assert_eq!(cfg.filters, vec!["player", "physics", "enemy"]);
        assert_eq!(cfg.tags, vec!["slow", "integration", "smoke"]);
        assert!(cfg.include_ignored);
        assert!(cfg.only_ignored);
        assert!(cfg.disallow_focus);
        assert!(cfg.fail_fast);
        assert!(cfg.quiet);
        assert!(cfg.no_quit);
        assert!(!cfg.check_orphans);
        assert!(cfg.suppress_godot_print);
        assert_eq!(cfg.color, ColorMode::Always);
        assert_eq!(cfg.default_timeout_secs, 25.5);
    }

    #[test]
    fn parses_color_modes_both_forms() {
        let mut cfg = RunnerConfig::default();
        cfg.parse_args(&to_strings(&["--color=never"])).unwrap();
        assert_eq!(cfg.color, ColorMode::Never);

        cfg.parse_args(&to_strings(&["--color", "auto"])).unwrap();
        assert_eq!(cfg.color, ColorMode::Auto);

        cfg.parse_args(&to_strings(&["--color=always"])).unwrap();
        assert_eq!(cfg.color, ColorMode::Always);
    }

    #[test]
    fn parses_equals_timeout_and_quiet_long_flag() {
        let mut cfg = RunnerConfig::default();
        let args = to_strings(&["--timeout=3.25", "--quiet"]);
        cfg.parse_args(&args).unwrap();
        assert_eq!(cfg.default_timeout_secs, 3.25);
        assert!(cfg.quiet);
    }

    #[test]
    fn cli_filters_override_base_config_filters() {
        let mut cfg = RunnerConfig {
            filters: vec!["inspector_filter".into()],
            ..Default::default()
        };
        cfg.parse_args(&to_strings(&["cli_filter"])).unwrap();
        assert_eq!(cfg.filters, vec!["cli_filter"]);

        let mut cfg2 = RunnerConfig {
            filters: vec!["inspector_filter".into()],
            ..Default::default()
        };
        cfg2.parse_args(&to_strings(&["--quiet"])).unwrap();
        assert_eq!(cfg2.filters, vec!["inspector_filter"]);
    }

    #[test]
    fn rejects_invalid_flags_and_values() {
        let mut cfg = RunnerConfig::default();
        assert!(cfg.parse_args(&to_strings(&["--bogus"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--timeout"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--timeout=0"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--timeout=-5"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--timeout=abc"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--tag="])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--filter="])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--color"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--color="])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--color=rainbow"])).is_err());
        assert!(cfg.parse_args(&to_strings(&["--color", "yes"])).is_err());
    }

    #[test]
    fn double_dash_treats_remaining_args_as_filters() {
        let mut cfg = RunnerConfig::default();
        cfg.parse_args(&to_strings(&["--", "--not-a-flag"]))
            .unwrap();
        assert_eq!(cfg.filters, vec!["--not-a-flag"]);
    }
}
