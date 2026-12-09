mod bootstrap;
mod cli;
mod config;
mod runner;

use crate::bootstrap::TempScript;
use crate::cli::Command;
use crate::config::EnvVars;

fn main() {
    let exit_code = match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("cargo-heckler: error: {err}");
            2
        }
    };
    std::process::exit(exit_code);
}

fn run() -> Result<i32, String> {
    let cmd = cli::parse_args(std::env::args().skip(1))?;

    match cmd {
        Command::Help(topic) => {
            print!("{}", cli::format_help(topic));
            Ok(0)
        }
        Command::Version => {
            println!("{}", cli::format_version());
            Ok(0)
        }
        Command::Init(init_args) => {
            let cwd = std::env::current_dir()
                .map_err(|e| format!("failed to determine current working directory: {e}"))?;
            let cfg = config::resolve_init_config(&init_args, &cwd)?;
            let path =
                bootstrap::write_runner_scene(&cfg.godot_project, &cfg.runner_class, cfg.force)?;
            println!(
                "Created `{}` (runner class `{}`). You can run it in the Godot Editor with F6.",
                path.display(),
                cfg.runner_class
            );
            Ok(0)
        }
        Command::Run(run_args) => {
            let cwd = std::env::current_dir()
                .map_err(|e| format!("failed to determine current working directory: {e}"))?;
            let env = EnvVars::from_process();
            let cfg = config::resolve_run_config(&run_args, &cwd, &env)?;

            if !cfg.no_build {
                let build_code = runner::run_cargo_build(&cfg)?;
                if build_code != 0 {
                    return Ok(build_code);
                }
            }

            if cfg.import {
                let mut import_cmd = runner::build_godot_import_command(&cfg);
                let import_code = runner::run_godot_piped(&mut import_cmd, &cfg.godot_bin)?;
                if import_code != 0 {
                    return Ok(import_code);
                }
            } else if !runner::extension_list_exists(&cfg.godot_project) {
                eprintln!(
                    "cargo-heckler: note: `{}` was not found.\n\
                     If Godot fails to load your GDExtension, re-run with `--import` \
                     (or open the project once in the Godot Editor).",
                    cfg.godot_project
                        .join(".godot")
                        .join("extension_list.cfg")
                        .display()
                );
            }

            let temp_script = if cfg.scene.is_none() {
                Some(
                    TempScript::create(&cfg.runner_class)
                        .map_err(|e| format!("failed to create temporary bootstrap script: {e}"))?,
                )
            } else {
                None
            };

            let color_env = runner::ColorEnv::from_process();
            let mut godot_cmd = runner::build_godot_test_command(
                &cfg,
                temp_script.as_ref().map(TempScript::path),
                color_env,
            );
            runner::run_godot_piped(&mut godot_cmd, &cfg.godot_bin)
        }
    }
}
