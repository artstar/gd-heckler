use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::config::ResolvedRunConfig;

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
pub fn build_godot_test_command(config: &ResolvedRunConfig, script_path: Option<&Path>) -> Command {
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

    if !config.forwarded_args.is_empty() {
        cmd.arg("--");
        cmd.args(&config.forwarded_args);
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
        let cmd = build_godot_test_command(&cfg, Some(script));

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

        let cmd = build_godot_test_command(&cfg, None);
        assert_eq!(
            cmd_args(&cmd),
            vec!["--verbose", "--path", "godot", "res://runner.tscn"]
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
