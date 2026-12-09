use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::config::ResolvedRunConfig;

/// Terminal and environment state used to decide automatic `--color` forwarding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ColorEnv {
    /// Whether `NO_COLOR` is set to a non-empty value.
    pub no_color: bool,
    /// Whether `CLICOLOR_FORCE` is set to a non-empty value other than `"0"`.
    pub clicolor_force: bool,
    /// Whether `cargo-heckler`'s own stdout is attached to a terminal.
    pub is_terminal: bool,
}

impl ColorEnv {
    /// Captures color-related environment variables and stdout TTY state from the current process.
    pub fn from_process() -> Self {
        Self::from_raw(
            std::env::var_os("NO_COLOR").as_deref(),
            std::env::var_os("CLICOLOR_FORCE").as_deref(),
            io::stdout().is_terminal(),
        )
    }

    /// Constructs a `ColorEnv` from raw `NO_COLOR` / `CLICOLOR_FORCE` values and TTY state.
    pub fn from_raw(
        no_color: Option<&OsStr>,
        clicolor_force: Option<&OsStr>,
        is_terminal: bool,
    ) -> Self {
        Self {
            no_color: no_color.is_some_and(|v| !v.is_empty()),
            clicolor_force: clicolor_force.is_some_and(|v| v != "0" && !v.is_empty()),
            is_terminal,
        }
    }
}

/// Returns `true` if `forwarded_args` already specifies `--color` or `--color=...` before any `--`.
pub fn has_color_arg(forwarded_args: &[String]) -> bool {
    for arg in forwarded_args {
        if arg == "--" {
            break;
        }
        if arg == "--color" || arg.starts_with("--color=") {
            return true;
        }
    }
    false
}

/// Returns `true` if `forwarded_args` already specifies `--suppress-godot-print` before any `--`.
pub fn has_suppress_godot_print_arg(forwarded_args: &[String]) -> bool {
    for arg in forwarded_args {
        if arg == "--" {
            break;
        }
        if arg == "--suppress-godot-print" {
            return true;
        }
    }
    false
}

/// Determines the `--color=...` flag to inject, or `None` if the user already specified one.
pub fn resolve_color_arg(forwarded_args: &[String], color_env: ColorEnv) -> Option<&'static str> {
    if has_color_arg(forwarded_args) {
        return None;
    }

    if color_env.no_color {
        Some("--color=never")
    } else if color_env.clicolor_force || color_env.is_terminal {
        Some("--color=always")
    } else {
        Some("--color=never")
    }
}

/// Builds the full list of user arguments forwarded to Godot after `--`.
///
/// Injects automatic `--color=...` (unless explicitly provided) and metadata-configured
/// `--suppress-godot-print` (unless already present) ahead of any user arguments so they
/// remain before any `--` positional-filter separator.
pub fn effective_forwarded_args(config: &ResolvedRunConfig, color_env: ColorEnv) -> Vec<String> {
    let mut args = Vec::with_capacity(config.forwarded_args.len() + 2);
    if let Some(color_arg) = resolve_color_arg(&config.forwarded_args, color_env) {
        args.push(color_arg.to_string());
    }
    if config.suppress_godot_print && !has_suppress_godot_print_arg(&config.forwarded_args) {
        args.push("--suppress-godot-print".to_string());
    }
    args.extend(config.forwarded_args.iter().cloned());
    args
}

/// Builds the `cargo build` command for the resolved configuration.
pub fn build_cargo_command(config: &ResolvedRunConfig) -> Command {
    let cargo_bin = std::env::var("CARGO")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "cargo".to_string());

    let mut cmd = Command::new(cargo_bin);
    cmd.arg("build");

    if let Some(manifest_path) = &config.manifest_path {
        cmd.arg("--manifest-path").arg(manifest_path);
    }
    if let Some(package) = &config.package {
        cmd.arg("-p").arg(package);
    }
    if let Some(feature) = &config.feature {
        cmd.arg("--features").arg(feature);
    }
    if config.release {
        cmd.arg("--release");
    }

    cmd.stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    cmd
}

/// Runs `cargo build` with inherited stdio and returns its exit code.
pub fn run_cargo_build(config: &ResolvedRunConfig) -> Result<i32, String> {
    let mut cmd = build_cargo_command(config);
    let status = cmd
        .status()
        .map_err(|e| format!("failed to run `cargo build`: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

/// Builds the `godot --headless --path <dir> --import` command.
pub fn build_godot_import_command(config: &ResolvedRunConfig) -> Command {
    let mut cmd = Command::new(&config.godot_bin);
    cmd.arg("--headless");
    if config.verbose_godot {
        cmd.arg("--verbose");
    }
    cmd.arg("--path").arg(&config.godot_project);
    cmd.arg("--import");
    cmd
}

/// Builds the Godot test-execution command using either an explicit scene or a temporary script.
pub fn build_godot_test_command(
    config: &ResolvedRunConfig,
    script_path: Option<&Path>,
    color_env: ColorEnv,
) -> Command {
    let mut cmd = Command::new(&config.godot_bin);
    if config.headless {
        cmd.arg("--headless");
    }
    if config.verbose_godot {
        cmd.arg("--verbose");
    }
    cmd.arg("--path").arg(&config.godot_project);

    if let Some(scene) = &config.scene {
        cmd.arg(scene);
    } else if let Some(script) = script_path {
        cmd.arg("--script").arg(script);
    }

    let forwarded = effective_forwarded_args(config, color_env);
    if !forwarded.is_empty() {
        cmd.arg("--");
        cmd.args(&forwarded);
    }

    cmd
}

/// Returns `true` if `<godot_project>/.godot/extension_list.cfg` exists.
pub fn extension_list_exists(godot_project: &Path) -> bool {
    godot_project
        .join(".godot")
        .join("extension_list.cfg")
        .is_file()
}

/// Runs a Godot subprocess with piped stdout and stderr, streaming lines live to our
/// stdout/stderr on two background threads and returning the subprocess exit code.
///
/// Piping stdout/stderr is essential on Windows because GUI-subsystem `godot.exe`
/// detaches and drops output when given inherited console handles.
pub fn run_godot_piped(cmd: &mut Command, godot_bin: &str) -> Result<i32, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|err| {
        if err.kind() == io::ErrorKind::NotFound {
            format!(
                "failed to launch Godot (`{godot_bin}` not found).\n\
                 hint: pass `--godot-bin <path>`, or set the `GODOT4_BIN` / `GODOT_BIN` environment variable."
            )
        } else {
            format!("failed to launch Godot (`{godot_bin}`): {err}")
        }
    })?;

    let stdout_handle = child
        .stdout
        .take()
        .map(|pipe| thread::spawn(move || stream_lines(pipe, io::stdout())));
    let stderr_handle = child
        .stderr
        .take()
        .map(|pipe| thread::spawn(move || stream_lines(pipe, io::stderr())));

    let status = child
        .wait()
        .map_err(|e| format!("failed while waiting for Godot (`{godot_bin}`): {e}"))?;

    if let Some(handle) = stdout_handle {
        let _ = handle.join();
    }
    if let Some(handle) = stderr_handle {
        let _ = handle.join();
    }

    Ok(status.code().unwrap_or(1))
}

fn stream_lines<R: Read, W: Write>(reader: R, mut writer: W) {
    let mut buf_reader = BufReader::new(reader);
    let mut line = Vec::new();
    loop {
        line.clear();
        match buf_reader.read_until(b'\n', &mut line) {
            Ok(0) => break,
            Ok(_) => {
                if writer.write_all(&line).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
            Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn sample_config() -> ResolvedRunConfig {
        ResolvedRunConfig {
            manifest_path: Some(PathBuf::from("rust/Cargo.toml")),
            package: Some("my-game".into()),
            godot_project: PathBuf::from("godot"),
            godot_bin: "godot4".into(),
            feature: Some("itest".into()),
            release: true,
            no_build: false,
            headless: true,
            scene: None,
            runner_class: "HecklerRunner".into(),
            import: false,
            verbose_godot: false,
            suppress_godot_print: false,
            forwarded_args: vec!["player".into(), "--fail-fast".into()],
        }
    }

    fn cmd_args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn cargo_build_command_includes_all_flags() {
        let cfg = sample_config();
        let cmd = build_cargo_command(&cfg);
        assert_eq!(
            cmd_args(&cmd),
            vec![
                "build",
                "--manifest-path",
                "rust/Cargo.toml",
                "-p",
                "my-game",
                "--features",
                "itest",
                "--release",
            ]
        );
    }

    #[test]
    fn cargo_build_command_omits_optional_flags_when_unset() {
        let mut cfg = sample_config();
        cfg.manifest_path = None;
        cfg.package = None;
        cfg.feature = None;
        cfg.release = false;

        let cmd = build_cargo_command(&cfg);
        assert_eq!(cmd_args(&cmd), vec!["build"]);
    }

    #[test]
    fn godot_test_command_with_temp_script_and_forwarded_args() {
        let cfg = sample_config();
        let script = Path::new("/tmp/gd_heckler_bootstrap.gd");
        let tty_env = ColorEnv {
            is_terminal: true,
            ..Default::default()
        };
        let cmd = build_godot_test_command(&cfg, Some(script), tty_env);

        assert_eq!(cmd.get_program().to_string_lossy(), "godot4");
        assert_eq!(
            cmd_args(&cmd),
            vec![
                "--headless",
                "--path",
                "godot",
                "--script",
                "/tmp/gd_heckler_bootstrap.gd",
                "--",
                "--color=always",
                "player",
                "--fail-fast",
            ]
        );
    }

    #[test]
    fn godot_test_command_windowed_explicit_scene_and_verbose() {
        let mut cfg = sample_config();
        cfg.headless = false;
        cfg.verbose_godot = true;
        cfg.scene = Some("res://runner.tscn".into());
        cfg.forwarded_args.clear();

        let non_tty_env = ColorEnv::default();
        let cmd = build_godot_test_command(&cfg, None, non_tty_env);
        assert_eq!(
            cmd_args(&cmd),
            vec![
                "--verbose",
                "--path",
                "godot",
                "res://runner.tscn",
                "--",
                "--color=never",
            ]
        );
    }

    #[test]
    fn color_env_from_raw_parses_no_color_and_clicolor_force() {
        assert_eq!(
            ColorEnv::from_raw(None, None, true),
            ColorEnv {
                no_color: false,
                clicolor_force: false,
                is_terminal: true,
            }
        );
        assert_eq!(
            ColorEnv::from_raw(Some(OsStr::new("")), Some(OsStr::new("0")), false),
            ColorEnv {
                no_color: false,
                clicolor_force: false,
                is_terminal: false,
            }
        );
        assert_eq!(
            ColorEnv::from_raw(Some(OsStr::new("1")), Some(OsStr::new("")), false),
            ColorEnv {
                no_color: true,
                clicolor_force: false,
                is_terminal: false,
            }
        );
        assert_eq!(
            ColorEnv::from_raw(None, Some(OsStr::new("1")), false),
            ColorEnv {
                no_color: false,
                clicolor_force: true,
                is_terminal: false,
            }
        );
    }

    #[test]
    fn resolve_color_arg_respects_explicit_flags_and_priority() {
        let tty = ColorEnv {
            is_terminal: true,
            ..Default::default()
        };
        let non_tty = ColorEnv::default();
        let no_color_all = ColorEnv {
            no_color: true,
            clicolor_force: true,
            is_terminal: true,
        };
        let force_non_tty = ColorEnv {
            no_color: false,
            clicolor_force: true,
            is_terminal: false,
        };

        // Explicit `--color=never` or `--color always` prevents injection.
        assert_eq!(resolve_color_arg(&["--color=never".into()], tty), None);
        assert_eq!(
            resolve_color_arg(&["--color".into(), "always".into()], no_color_all),
            None
        );
        assert_eq!(
            resolve_color_arg(&["player".into(), "--color=auto".into()], non_tty),
            None
        );

        // Priority when unset: NO_COLOR > CLICOLOR_FORCE > is_terminal.
        assert_eq!(resolve_color_arg(&[], no_color_all), Some("--color=never"));
        assert_eq!(
            resolve_color_arg(&[], force_non_tty),
            Some("--color=always")
        );
        assert_eq!(resolve_color_arg(&[], tty), Some("--color=always"));
        assert_eq!(resolve_color_arg(&[], non_tty), Some("--color=never"));
    }

    #[test]
    fn forwarded_args_inject_color_and_suppress_before_double_dash() {
        let mut cfg = sample_config();
        cfg.suppress_godot_print = true;
        cfg.forwarded_args = vec![
            "--".into(),
            "--color=never".into(),
            "--suppress-godot-print".into(),
        ];

        let tty = ColorEnv {
            is_terminal: true,
            ..Default::default()
        };
        // Flags after `--` are positional filters, so both `--color=always` and
        // `--suppress-godot-print` must still be injected ahead of `--`.
        assert_eq!(
            effective_forwarded_args(&cfg, tty),
            vec![
                "--color=always",
                "--suppress-godot-print",
                "--",
                "--color=never",
                "--suppress-godot-print",
            ]
        );
    }

    #[test]
    fn forwarded_args_do_not_duplicate_explicit_color_or_suppress() {
        let mut cfg = sample_config();
        cfg.suppress_godot_print = true;
        cfg.forwarded_args = vec![
            "--color=never".into(),
            "--suppress-godot-print".into(),
            "--".into(),
            "player".into(),
        ];

        let tty = ColorEnv {
            is_terminal: true,
            ..Default::default()
        };
        assert_eq!(
            effective_forwarded_args(&cfg, tty),
            vec!["--color=never", "--suppress-godot-print", "--", "player"]
        );
    }

    #[test]
    fn godot_test_command_injects_suppress_godot_print_from_metadata() {
        let mut cfg = sample_config();
        cfg.suppress_godot_print = true;
        cfg.forwarded_args = vec!["player".into()];

        let cmd = build_godot_test_command(&cfg, None, ColorEnv::default());
        assert_eq!(
            cmd_args(&cmd),
            vec![
                "--headless",
                "--path",
                "godot",
                "--",
                "--color=never",
                "--suppress-godot-print",
                "player",
            ]
        );
    }

    #[test]
    fn godot_import_command_args() {
        let cfg = sample_config();
        let cmd = build_godot_import_command(&cfg);
        assert_eq!(
            cmd_args(&cmd),
            vec!["--headless", "--path", "godot", "--import"]
        );
    }

    #[test]
    fn run_godot_piped_streams_output_and_returns_exit_code() {
        let cargo_bin = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let mut cmd = Command::new(&cargo_bin);
        cmd.arg("--version");
        let code = run_godot_piped(&mut cmd, &cargo_bin).unwrap();
        assert_eq!(code, 0);
    }

    #[test]
    fn run_godot_piped_reports_helpful_error_when_binary_missing() {
        let missing = "definitely_nonexistent_godot_binary_xyz_12345";
        let mut cmd = Command::new(missing);
        let err = run_godot_piped(&mut cmd, missing).unwrap_err();
        assert!(err.contains("GODOT4_BIN"));
        assert!(err.contains("--godot-bin"));
    }
}
