use std::path::PathBuf;

/// Top-level command parsed from CLI arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Build (optional) and run tests in Godot.
    Run(RunArgs),
    /// Generate a `runner.tscn` scene in the Godot project directory.
    Init(InitArgs),
    /// Print help text and exit.
    Help(HelpTopic),
    /// Print version string and exit.
    Version,
}

/// Which help text to display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpTopic {
    General,
    Init,
}

/// Parsed CLI options for the default run mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunArgs {
    pub manifest_path: Option<PathBuf>,
    pub package: Option<String>,
    pub godot_project: Option<PathBuf>,
    pub godot_bin: Option<String>,
    pub feature: Option<String>,
    pub no_feature: bool,
    pub release: bool,
    pub no_build: bool,
    pub windowed: bool,
    pub scene: Option<String>,
    pub runner_class: Option<String>,
    pub import: bool,
    pub verbose_godot: bool,
    pub forwarded_args: Vec<String>,
}

/// Parsed CLI options for the `init` subcommand.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InitArgs {
    pub manifest_path: Option<PathBuf>,
    pub package: Option<String>,
    pub godot_project: Option<PathBuf>,
    pub runner_class: Option<String>,
    pub force: bool,
}

/// Parses CLI arguments (excluding `argv[0]`).
///
/// Strips a leading `"heckler"` argument so both `cargo heckler ...` and
/// standalone `cargo-heckler ...` invocations behave identically.
pub fn parse_args<I, S>(iter: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let raw: Vec<String> = iter.into_iter().map(Into::into).collect();
    let args: &[String] = match raw.first().map(String::as_str) {
        Some("heckler") => &raw[1..],
        _ => &raw[..],
    };

    if args.first().map(String::as_str) == Some("init") {
        return parse_init_args(&args[1..]);
    }

    parse_run_args(args)
}

fn parse_init_args(args: &[String]) -> Result<Command, String> {
    let mut init = InitArgs::default();
    let mut i = 0;

    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-h" || arg == "--help" {
            return Ok(Command::Help(HelpTopic::Init));
        }
        if arg == "-V" || arg == "--version" {
            return Ok(Command::Version);
        }
        if arg == "--force" || arg == "-f" {
            init.force = true;
            i += 1;
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--manifest-path", None, false)? {
            init.manifest_path = Some(PathBuf::from(val));
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--package", Some("-p"), false)? {
            init.package = Some(val);
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--godot-project", None, false)? {
            init.godot_project = Some(PathBuf::from(val));
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--runner-class", None, false)? {
            init.runner_class = Some(val);
            continue;
        }

        return Err(format!(
            "unknown argument for `init`: `{arg}` (run `cargo heckler init --help` for usage)"
        ));
    }

    Ok(Command::Init(init))
}

fn parse_run_args(args: &[String]) -> Result<Command, String> {
    let mut run = RunArgs::default();
    let mut after_double_dash = false;
    let mut i = 0;

    while i < args.len() {
        let arg = args[i].as_str();
        if after_double_dash {
            run.forwarded_args.push(arg.to_string());
            i += 1;
            continue;
        }

        if arg == "--" {
            after_double_dash = true;
            i += 1;
            continue;
        }

        if arg == "-h" || arg == "--help" {
            return Ok(Command::Help(HelpTopic::General));
        }
        if arg == "-V" || arg == "--version" {
            return Ok(Command::Version);
        }

        if let Some(val) = take_opt_value(args, &mut i, "--manifest-path", None, false)? {
            run.manifest_path = Some(PathBuf::from(val));
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--package", Some("-p"), false)? {
            run.package = Some(val);
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--godot-project", None, false)? {
            run.godot_project = Some(PathBuf::from(val));
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--godot-bin", None, false)? {
            run.godot_bin = Some(val);
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--feature", None, true)? {
            run.feature = Some(val);
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--scene", None, false)? {
            run.scene = Some(val);
            continue;
        }
        if let Some(val) = take_opt_value(args, &mut i, "--runner-class", None, false)? {
            run.runner_class = Some(val);
            continue;
        }

        match arg {
            "--no-feature" => {
                run.no_feature = true;
                i += 1;
            }
            "--release" => {
                run.release = true;
                i += 1;
            }
            "--no-build" => {
                run.no_build = true;
                i += 1;
            }
            "--windowed" => {
                run.windowed = true;
                i += 1;
            }
            "--import" => {
                run.import = true;
                i += 1;
            }
            "--verbose-godot" => {
                run.verbose_godot = true;
                i += 1;
            }
            _ => {
                // Unknown flags and positional args are forwarded transparently to gd-heckler.
                run.forwarded_args.push(arg.to_string());
                i += 1;
            }
        }
    }

    Ok(Command::Run(run))
}

/// Checks if `args[*i]` matches `long` (or optional `short`) in either `--opt <val>` or
/// `--opt=<val>` form. Advances `*i` past the consumed tokens when matched.
fn take_opt_value(
    args: &[String],
    i: &mut usize,
    long: &str,
    short: Option<&str>,
    allow_empty: bool,
) -> Result<Option<String>, String> {
    let arg = args[*i].as_str();

    if let Some(rest) = arg.strip_prefix(long)
        && let Some(val) = rest.strip_prefix('=')
    {
        if val.is_empty() && !allow_empty {
            return Err(format!("option `{long}` requires a non-empty value"));
        }
        *i += 1;
        return Ok(Some(val.to_string()));
    }

    let matched = arg == long || short.is_some_and(|s| arg == s);
    if !matched {
        return Ok(None);
    }

    if *i + 1 >= args.len() {
        return Err(format!("option `{arg}` requires a value"));
    }
    let val = &args[*i + 1];
    if val.is_empty() && !allow_empty {
        return Err(format!("option `{arg}` requires a non-empty value"));
    }
    *i += 2;
    Ok(Some(val.clone()))
}

/// Returns the formatted version string (`cargo-heckler <version>`).
pub fn format_version() -> String {
    format!("cargo-heckler {}", env!("CARGO_PKG_VERSION"))
}

/// Returns usage text for the requested help topic.
pub fn format_help(topic: HelpTopic) -> &'static str {
    match topic {
        HelpTopic::General => GENERAL_HELP,
        HelpTopic::Init => INIT_HELP,
    }
}

const GENERAL_HELP: &str = "\
cargo-heckler — CLI launcher for running gd-heckler integration tests in Godot

USAGE:
    cargo heckler [LAUNCHER_OPTIONS] [--] [RUNNER_ARGS / FILTERS...]
    cargo heckler init [OPTIONS]

SUBCOMMANDS:
    init                      Create a `runner.tscn` scene in the Godot project for F6 editor runs

LAUNCHER OPTIONS:
    --manifest-path <PATH>    Path to Cargo.toml (default: search upward from CWD)
    -p, --package <PKG>       Cargo package to build (`cargo build -p <PKG>`)
    --godot-project <DIR>     Path to Godot project directory (containing `project.godot`)
    --godot-bin <PATH>        Path to Godot executable (overrides GODOT4_BIN / GODOT_BIN)
    --feature <NAME>          Cargo feature to enable during build (auto-detects `itest`)
    --no-feature              Do not pass `--features` to `cargo build`
    --release                 Build with `--release`
    --no-build                Skip `cargo build` and launch Godot directly
    --windowed                Omit `--headless` so tests run in a visible window
    --scene <RES_PATH>        Run an explicit scene (e.g. `res://runner.tscn`) instead of temp script
    --runner-class <NAME>     GDExtension runner class to instantiate (default: `HecklerRunner`)
    --import                  Run `godot --headless --path <DIR> --import` before running tests
    --verbose-godot           Pass `--verbose` to Godot
    -h, --help                Print this help message
    -V, --version             Print version information

COMMON RUNNER ARGS (forwarded transparently to gd-heckler):
    [FILTERS...]              Substring filters matching test names (e.g. `player wire`)
    --filter <PATTERN>        Filter tests by substring (repeatable)
    --tag <TAG>               Run only tests carrying the given tag (repeatable/comma-separated)
    --fail-fast               Abort after the first failing test
    --ignored                 Run only `#[ignore]` / `#[gdtest(ignore)]` tests
    --include-ignored         Run ignored tests in addition to normal tests
    --disallow-focus          Fail the run if any test is marked `focus`
    --timeout <SECS>          Default async test timeout in seconds
    -q, --quiet               Suppress per-test passing/ignored output
    --color <WHEN>            Colorize output: auto, always, never
    --suppress-godot-print    Suppress godot_print!() / GDScript print() during tests
    --no-quit                 Keep Godot open after tests finish
    --no-orphan-check         Disable orphan node leak checks

CONFIGURATION:
    Optional settings can be placed in `Cargo.toml` under `[package.metadata.heckler]`
    or `[workspace.metadata.heckler]`:
        godot_project = \"../godot\"
        feature = \"itest\"          # set to \"\" to disable `--features`
        godot_bin = \"godot\"
        scene = \"res://runner.tscn\"
        runner_class = \"HecklerRunner\"
        suppress_godot_print = true

    Godot binary resolution: --godot-bin > GODOT4_BIN > GODOT_BIN > metadata > \"godot\"
";

const INIT_HELP: &str = "\
cargo-heckler init — create a `runner.tscn` scene for running tests inside the Godot Editor (F6)

USAGE:
    cargo heckler init [OPTIONS]

OPTIONS:
    --manifest-path <PATH>    Path to Cargo.toml (default: search upward from CWD)
    -p, --package <PKG>       Cargo package whose metadata is consulted
    --godot-project <DIR>     Path to Godot project directory (containing `project.godot`)
    --runner-class <NAME>     GDExtension runner class name (default: `HecklerRunner`)
    -f, --force               Overwrite an existing `runner.tscn`
    -h, --help                Print this help message
    -V, --version             Print version information
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_leading_heckler_subcommand_arg() {
        let cmd = parse_args(["heckler", "--windowed", "player"]).unwrap();
        let expected = Command::Run(RunArgs {
            windowed: true,
            forwarded_args: vec!["player".into()],
            ..Default::default()
        });
        assert_eq!(cmd, expected);
    }

    #[test]
    fn works_without_leading_heckler_arg() {
        let cmd = parse_args(["--no-build", "--fail-fast"]).unwrap();
        let expected = Command::Run(RunArgs {
            no_build: true,
            forwarded_args: vec!["--fail-fast".into()],
            ..Default::default()
        });
        assert_eq!(cmd, expected);
    }

    #[test]
    fn parses_all_launcher_options_space_and_equals() {
        let cmd = parse_args([
            "heckler",
            "--manifest-path",
            "rust/Cargo.toml",
            "-p",
            "my-game",
            "--godot-project=../godot",
            "--godot-bin",
            "/usr/bin/godot4",
            "--feature=custom_itest",
            "--no-feature",
            "--release",
            "--no-build",
            "--windowed",
            "--scene=res://runner.tscn",
            "--runner-class",
            "CustomRunner",
            "--import",
            "--verbose-godot",
        ])
        .unwrap();

        assert_eq!(
            cmd,
            Command::Run(RunArgs {
                manifest_path: Some(PathBuf::from("rust/Cargo.toml")),
                package: Some("my-game".into()),
                godot_project: Some(PathBuf::from("../godot")),
                godot_bin: Some("/usr/bin/godot4".into()),
                feature: Some("custom_itest".into()),
                no_feature: true,
                release: true,
                no_build: true,
                windowed: true,
                scene: Some("res://runner.tscn".into()),
                runner_class: Some("CustomRunner".into()),
                import: true,
                verbose_godot: true,
                forwarded_args: vec![],
            })
        );
    }

    #[test]
    fn forwards_runner_flags_and_positionals_transparently() {
        let cmd = parse_args([
            "heckler",
            "--release",
            "player",
            "wire",
            "--filter",
            "combat",
            "--tag",
            "smoke",
            "--fail-fast",
            "--ignored",
            "--include-ignored",
            "--disallow-focus",
            "--timeout",
            "30",
            "--quiet",
            "-q",
            "--color",
            "always",
            "--suppress-godot-print",
            "--no-quit",
            "--no-orphan-check",
        ])
        .unwrap();

        assert_eq!(
            cmd,
            Command::Run(RunArgs {
                release: true,
                forwarded_args: vec![
                    "player".into(),
                    "wire".into(),
                    "--filter".into(),
                    "combat".into(),
                    "--tag".into(),
                    "smoke".into(),
                    "--fail-fast".into(),
                    "--ignored".into(),
                    "--include-ignored".into(),
                    "--disallow-focus".into(),
                    "--timeout".into(),
                    "30".into(),
                    "--quiet".into(),
                    "-q".into(),
                    "--color".into(),
                    "always".into(),
                    "--suppress-godot-print".into(),
                    "--no-quit".into(),
                    "--no-orphan-check".into(),
                ],
                ..Default::default()
            })
        );
    }

    #[test]
    fn double_dash_forwards_everything_verbatim() {
        let cmd = parse_args(["heckler", "--", "--windowed", "--help", "-V", "init"]).unwrap();
        assert_eq!(
            cmd,
            Command::Run(RunArgs {
                forwarded_args: vec![
                    "--windowed".into(),
                    "--help".into(),
                    "-V".into(),
                    "init".into(),
                ],
                ..Default::default()
            })
        );
    }

    #[test]
    fn parses_init_subcommand() {
        let cmd = parse_args([
            "heckler",
            "init",
            "--godot-project",
            "../godot",
            "--runner-class=MyRunner",
            "--force",
        ])
        .unwrap();

        assert_eq!(
            cmd,
            Command::Init(InitArgs {
                manifest_path: None,
                package: None,
                godot_project: Some(PathBuf::from("../godot")),
                runner_class: Some("MyRunner".into()),
                force: true,
            })
        );
    }

    #[test]
    fn init_rejects_unknown_argument() {
        let err = parse_args(["heckler", "init", "--bogus"]).unwrap_err();
        assert!(err.contains("unknown argument"));
    }

    #[test]
    fn help_and_version_flags() {
        assert_eq!(
            parse_args(["heckler", "-h"]).unwrap(),
            Command::Help(HelpTopic::General)
        );
        assert_eq!(
            parse_args(["--help"]).unwrap(),
            Command::Help(HelpTopic::General)
        );
        assert_eq!(
            parse_args(["heckler", "init", "--help"]).unwrap(),
            Command::Help(HelpTopic::Init)
        );
        assert_eq!(parse_args(["heckler", "-V"]).unwrap(), Command::Version);
        assert_eq!(parse_args(["--version"]).unwrap(), Command::Version);
        assert!(format_version().starts_with("cargo-heckler "));
        let general_help = format_help(HelpTopic::General);
        assert!(general_help.contains("--godot-project"));
        assert!(general_help.contains("--color <WHEN>"));
        assert!(general_help.contains("--suppress-godot-print"));
        assert!(general_help.contains("suppress_godot_print = true"));
        assert!(format_help(HelpTopic::Init).contains("--force"));
    }

    #[test]
    fn missing_or_empty_option_values_error() {
        assert!(parse_args(["--godot-project"]).is_err());
        assert!(parse_args(["--godot-project="]).is_err());
        assert!(parse_args(["-p"]).is_err());
        assert!(parse_args(["--scene="]).is_err());
        // Empty `--feature` is allowed to explicitly disable features.
        let cmd = parse_args(["--feature="]).unwrap();
        assert_eq!(
            cmd,
            Command::Run(RunArgs {
                feature: Some(String::new()),
                ..Default::default()
            })
        );
    }
}
