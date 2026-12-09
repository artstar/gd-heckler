use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::cli::{InitArgs, RunArgs};

pub const DEFAULT_GODOT_BIN: &str = "godot";
pub const DEFAULT_RUNNER_CLASS: &str = "HecklerRunner";
pub const DEFAULT_AUTO_FEATURE: &str = "itest";

const AUTO_DETECT_CANDIDATES: &[&str] = &["../godot", "godot", "tests/godot", "."];

/// Environment variables consulted during configuration resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvVars {
    pub godot4_bin: Option<String>,
    pub godot_bin: Option<String>,
}

impl EnvVars {
    /// Captures relevant environment variables from the current process.
    pub fn from_process() -> Self {
        Self {
            godot4_bin: std::env::var("GODOT4_BIN").ok().filter(|s| !s.is_empty()),
            godot_bin: std::env::var("GODOT_BIN").ok().filter(|s| !s.is_empty()),
        }
    }
}

/// Fully resolved configuration for running tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRunConfig {
    pub manifest_path: Option<PathBuf>,
    pub package: Option<String>,
    pub godot_project: PathBuf,
    pub godot_bin: String,
    pub feature: Option<String>,
    pub release: bool,
    pub no_build: bool,
    pub headless: bool,
    pub scene: Option<String>,
    pub runner_class: String,
    pub import: bool,
    pub verbose_godot: bool,
    pub suppress_godot_print: bool,
    pub forwarded_args: Vec<String>,
}

/// Fully resolved configuration for `cargo heckler init`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedInitConfig {
    pub godot_project: PathBuf,
    pub runner_class: String,
    pub force: bool,
}

#[derive(Debug, Default, Deserialize)]
struct CargoManifest {
    package: Option<PackageSection>,
    workspace: Option<WorkspaceSection>,
    #[serde(default)]
    features: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
struct PackageSection {
    name: Option<String>,
    metadata: Option<MetadataSection>,
}

#[derive(Debug, Default, Deserialize)]
struct WorkspaceSection {
    #[serde(default)]
    members: Vec<String>,
    metadata: Option<MetadataSection>,
}

#[derive(Debug, Default, Deserialize)]
struct MetadataSection {
    heckler: Option<HecklerMetadata>,
}

#[derive(Debug, Default, Clone, Deserialize)]
struct HecklerMetadata {
    godot_project: Option<String>,
    feature: Option<String>,
    godot_bin: Option<String>,
    scene: Option<String>,
    runner_class: Option<String>,
    suppress_godot_print: Option<bool>,
}

#[derive(Debug, Default)]
struct ResolvedMetadata {
    manifest_path: Option<PathBuf>,
    auto_detect_bases: Vec<PathBuf>,
    godot_project: Option<PathBuf>,
    feature: Option<String>,
    godot_bin: Option<String>,
    scene: Option<String>,
    runner_class: Option<String>,
    suppress_godot_print: Option<bool>,
    has_itest_feature: bool,
}

impl ResolvedMetadata {
    fn apply_layer(&mut self, meta: HecklerMetadata, manifest_dir: &Path) {
        if self.godot_project.is_none()
            && let Some(project) = meta.godot_project.filter(|s| !s.is_empty())
        {
            self.godot_project = Some(normalize_path(&resolve_relative(
                manifest_dir,
                Path::new(&project),
            )));
        }
        if self.feature.is_none()
            && let Some(feature) = meta.feature
        {
            self.feature = Some(feature);
        }
        if self.godot_bin.is_none()
            && let Some(bin) = meta.godot_bin.filter(|s| !s.is_empty())
        {
            self.godot_bin = Some(bin);
        }
        if self.scene.is_none()
            && let Some(scene) = meta.scene.filter(|s| !s.is_empty())
        {
            self.scene = Some(scene);
        }
        if self.runner_class.is_none()
            && let Some(runner_class) = meta.runner_class.filter(|s| !s.is_empty())
        {
            self.runner_class = Some(runner_class);
        }
        if self.suppress_godot_print.is_none()
            && let Some(suppress) = meta.suppress_godot_print
        {
            self.suppress_godot_print = Some(suppress);
        }
    }
}

/// Resolves run-mode configuration from CLI args, `Cargo.toml` metadata, and environment variables.
pub fn resolve_run_config(
    args: &RunArgs,
    cwd: &Path,
    env: &EnvVars,
) -> Result<ResolvedRunConfig, String> {
    let meta = load_metadata(args.manifest_path.as_deref(), args.package.as_deref(), cwd)?;

    if !args.no_build && meta.manifest_path.is_none() {
        return Err(format!(
            "could not find `Cargo.toml` in `{}` or any parent directory.\n\
             hint: run inside a Cargo project, pass `--manifest-path <path>`, or use `--no-build`.",
            cwd.display()
        ));
    }

    let godot_bin = resolve_godot_bin(args.godot_bin.as_deref(), env, meta.godot_bin.as_deref());
    let godot_project = resolve_godot_project(args.godot_project.as_deref(), &meta, cwd)?;
    let feature = resolve_feature(
        args.no_feature,
        args.feature.as_deref(),
        meta.feature.as_deref(),
        meta.has_itest_feature,
    );
    let scene = args
        .scene
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(meta.scene.as_deref())
        .map(ToOwned::to_owned);
    let runner_class = args
        .runner_class
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(meta.runner_class.as_deref())
        .unwrap_or(DEFAULT_RUNNER_CLASS)
        .to_string();

    Ok(ResolvedRunConfig {
        manifest_path: meta.manifest_path,
        package: args.package.clone(),
        godot_project,
        godot_bin,
        feature,
        release: args.release,
        no_build: args.no_build,
        headless: !args.windowed,
        scene,
        runner_class,
        import: args.import,
        verbose_godot: args.verbose_godot,
        suppress_godot_print: meta.suppress_godot_print == Some(true),
        forwarded_args: args.forwarded_args.clone(),
    })
}

/// Resolves `init`-mode configuration from CLI args and `Cargo.toml` metadata.
pub fn resolve_init_config(args: &InitArgs, cwd: &Path) -> Result<ResolvedInitConfig, String> {
    let meta = load_metadata(args.manifest_path.as_deref(), args.package.as_deref(), cwd)?;
    let godot_project = resolve_godot_project(args.godot_project.as_deref(), &meta, cwd)?;
    let runner_class = args
        .runner_class
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(meta.runner_class.as_deref())
        .unwrap_or(DEFAULT_RUNNER_CLASS)
        .to_string();

    Ok(ResolvedInitConfig {
        godot_project,
        runner_class,
        force: args.force,
    })
}

fn resolve_godot_bin(cli: Option<&str>, env: &EnvVars, meta: Option<&str>) -> String {
    cli.filter(|s| !s.is_empty())
        .or_else(|| env.godot4_bin.as_deref().filter(|s| !s.is_empty()))
        .or_else(|| env.godot_bin.as_deref().filter(|s| !s.is_empty()))
        .or_else(|| meta.filter(|s| !s.is_empty()))
        .unwrap_or(DEFAULT_GODOT_BIN)
        .to_string()
}

fn resolve_feature(
    no_feature: bool,
    cli_feature: Option<&str>,
    meta_feature: Option<&str>,
    has_itest_feature: bool,
) -> Option<String> {
    if no_feature {
        return None;
    }
    if let Some(f) = cli_feature {
        return (!f.is_empty()).then(|| f.to_string());
    }
    if let Some(f) = meta_feature {
        return (!f.is_empty()).then(|| f.to_string());
    }
    if has_itest_feature {
        return Some(DEFAULT_AUTO_FEATURE.to_string());
    }
    None
}

fn resolve_godot_project(
    cli_project: Option<&Path>,
    meta: &ResolvedMetadata,
    cwd: &Path,
) -> Result<PathBuf, String> {
    if let Some(dir) = cli_project {
        let resolved = normalize_path(&resolve_relative(cwd, dir));
        if resolved.join("project.godot").is_file() {
            return Ok(resolved);
        }
        return Err(format!(
            "no `project.godot` found in `{}`.\n\
             hint: pass `--godot-project <dir>` pointing to the directory containing `project.godot`, \
             or set `godot_project = \"...\"` under `[package.metadata.heckler]` in `Cargo.toml`.",
            resolved.display()
        ));
    }

    if let Some(dir) = &meta.godot_project {
        if dir.join("project.godot").is_file() {
            return Ok(dir.clone());
        }
        return Err(format!(
            "configured `godot_project` (`{}`) does not contain `project.godot`.\n\
             hint: update `godot_project` in `[package.metadata.heckler]` / `[workspace.metadata.heckler]`, \
             or override it with `--godot-project <dir>`.",
            dir.display()
        ));
    }

    for base in &meta.auto_detect_bases {
        for rel in AUTO_DETECT_CANDIDATES {
            let candidate = normalize_path(&base.join(rel));
            if candidate.join("project.godot").is_file() {
                return Ok(candidate);
            }
        }
    }

    let primary_base = meta
        .auto_detect_bases
        .first()
        .map(PathBuf::as_path)
        .unwrap_or(cwd);

    Err(format!(
        "could not locate a Godot project (`project.godot` not found in `../godot`, `./godot`, \
         `./tests/godot`, or `.` relative to `{}`).\n\
         hint: pass `--godot-project <dir>` or add to `Cargo.toml`:\n\
         \n\
         [package.metadata.heckler]\n\
         godot_project = \"../path/to/godot\"",
        primary_base.display()
    ))
}

fn load_metadata(
    cli_manifest_path: Option<&Path>,
    package: Option<&str>,
    cwd: &Path,
) -> Result<ResolvedMetadata, String> {
    let manifest_path = match cli_manifest_path {
        Some(path) => {
            let resolved = normalize_path(&resolve_relative(cwd, path));
            if !resolved.is_file() {
                return Err(format!(
                    "manifest path `{}` does not exist or is not a file",
                    resolved.display()
                ));
            }
            Some(resolved)
        }
        None => find_manifest_upward(cwd),
    };

    let Some(manifest_path) = manifest_path else {
        return Ok(ResolvedMetadata {
            manifest_path: None,
            auto_detect_bases: vec![normalize_path(cwd)],
            ..Default::default()
        });
    };

    let manifest_dir = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| normalize_path(cwd));
    let manifest = read_manifest(&manifest_path)?;

    let mut resolved = ResolvedMetadata {
        manifest_path: Some(manifest_path.clone()),
        ..Default::default()
    };

    // If invoked at a workspace root with `-p <pkg>`, consult that workspace member's
    // `[package.metadata.heckler]` and `[features]` first.
    let target_member = package.and_then(|pkg_name| {
        let same_package =
            manifest.package.as_ref().and_then(|p| p.name.as_deref()) == Some(pkg_name);
        if same_package {
            return None;
        }
        manifest
            .workspace
            .as_ref()
            .and_then(|ws| find_workspace_member(&manifest_dir, &ws.members, pkg_name))
    });

    if let Some((member_dir, member_manifest)) = target_member {
        resolved.has_itest_feature = member_manifest.features.contains_key(DEFAULT_AUTO_FEATURE);
        resolved.auto_detect_bases.push(member_dir.clone());
        resolved.auto_detect_bases.push(manifest_dir.clone());

        if let Some(meta) = member_manifest
            .package
            .and_then(|p| p.metadata)
            .and_then(|m| m.heckler)
        {
            resolved.apply_layer(meta, &member_dir);
        }
        if let Some(meta) = manifest
            .workspace
            .and_then(|w| w.metadata)
            .and_then(|m| m.heckler)
        {
            resolved.apply_layer(meta, &manifest_dir);
        }
        return Ok(resolved);
    }

    resolved.has_itest_feature = manifest.features.contains_key(DEFAULT_AUTO_FEATURE);
    resolved.auto_detect_bases.push(manifest_dir.clone());

    if let Some(meta) = manifest
        .package
        .and_then(|p| p.metadata)
        .and_then(|m| m.heckler)
    {
        resolved.apply_layer(meta, &manifest_dir);
    }

    if let Some(meta) = manifest
        .workspace
        .as_ref()
        .and_then(|w| w.metadata.as_ref())
        .and_then(|m| m.heckler.clone())
    {
        resolved.apply_layer(meta, &manifest_dir);
    } else if manifest.workspace.is_none()
        && let Some((ws_dir, ws_manifest)) = find_enclosing_workspace(&manifest_dir)
    {
        if let Some(meta) = ws_manifest
            .workspace
            .and_then(|w| w.metadata)
            .and_then(|m| m.heckler)
        {
            resolved.apply_layer(meta, &ws_dir);
        }
        resolved.auto_detect_bases.push(ws_dir);
    }

    Ok(resolved)
}

fn find_manifest_upward(start: &Path) -> Option<PathBuf> {
    let mut current = normalize_path(start);
    loop {
        let candidate = current.join("Cargo.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if !current.pop() {
            return None;
        }
    }
}

fn find_enclosing_workspace(member_dir: &Path) -> Option<(PathBuf, CargoManifest)> {
    let mut current = member_dir.parent()?.to_path_buf();
    loop {
        let candidate = current.join("Cargo.toml");
        if candidate.is_file()
            && let Ok(parsed) = read_manifest(&candidate)
            && parsed.workspace.is_some()
        {
            return Some((current, parsed));
        }
        if !current.pop() {
            return None;
        }
    }
}

fn find_workspace_member(
    workspace_dir: &Path,
    members: &[String],
    package_name: &str,
) -> Option<(PathBuf, CargoManifest)> {
    for pattern in members {
        let candidate_dirs = expand_member_pattern(workspace_dir, pattern);
        for dir in candidate_dirs {
            let manifest_path = dir.join("Cargo.toml");
            if !manifest_path.is_file() {
                continue;
            }
            if let Ok(parsed) = read_manifest(&manifest_path)
                && parsed.package.as_ref().and_then(|p| p.name.as_deref()) == Some(package_name)
            {
                return Some((normalize_path(&dir), parsed));
            }
        }
    }
    None
}

fn expand_member_pattern(workspace_dir: &Path, pattern: &str) -> Vec<PathBuf> {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        let base = workspace_dir.join(prefix);
        let Ok(entries) = fs::read_dir(base) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    } else if pattern == "*" {
        let Ok(entries) = fs::read_dir(workspace_dir) else {
            return Vec::new();
        };
        entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    } else {
        vec![workspace_dir.join(pattern)]
    }
}

fn read_manifest(path: &Path) -> Result<CargoManifest, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
    toml::from_str::<CargoManifest>(&content)
        .map_err(|e| format!("failed to parse `{}`: {e}", path.display()))
}

fn resolve_relative(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Lexically normalizes `.` and `..` components without using `fs::canonicalize`
/// (which adds `\\?\` verbatim prefixes on Windows that Godot can reject).
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut stack: Vec<Component<'_>> = Vec::new();

    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match stack.last() {
                Some(Component::Normal(_)) => {
                    stack.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                Some(Component::ParentDir) | None => {
                    stack.push(comp);
                }
                Some(Component::CurDir) => unreachable!(),
            },
            other => stack.push(other),
        }
    }

    if stack.is_empty() {
        PathBuf::from(".")
    } else {
        stack.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let n = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "cargo_heckler_cfg_test_{}_{}_{}",
                label,
                std::process::id(),
                n
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn write(&self, rel: &str, content: &str) -> PathBuf {
            let full = self.path.join(rel);
            if let Some(parent) = full.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(&full, content).unwrap();
            full
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn godot_bin_resolution_priority() {
        let td = TestDir::new("godot_bin");
        td.write(
            "Cargo.toml",
            r#"
[package]
name = "demo"
version = "0.1.0"

[package.metadata.heckler]
godot_bin = "meta-godot"
"#,
        );
        td.write("godot/project.godot", "");

        let args_default = RunArgs::default();
        // Default from metadata
        let cfg = resolve_run_config(&args_default, &td.path, &EnvVars::default()).unwrap();
        assert_eq!(cfg.godot_bin, "meta-godot");

        // GODOT_BIN overrides metadata
        let env_godot = EnvVars {
            godot4_bin: None,
            godot_bin: Some("env-godot".into()),
        };
        let cfg = resolve_run_config(&args_default, &td.path, &env_godot).unwrap();
        assert_eq!(cfg.godot_bin, "env-godot");

        // GODOT4_BIN overrides GODOT_BIN
        let env_godot4 = EnvVars {
            godot4_bin: Some("env-godot4".into()),
            godot_bin: Some("env-godot".into()),
        };
        let cfg = resolve_run_config(&args_default, &td.path, &env_godot4).unwrap();
        assert_eq!(cfg.godot_bin, "env-godot4");

        // CLI --godot-bin overrides everything
        let args_cli = RunArgs {
            godot_bin: Some("cli-godot".into()),
            ..Default::default()
        };
        let cfg = resolve_run_config(&args_cli, &td.path, &env_godot4).unwrap();
        assert_eq!(cfg.godot_bin, "cli-godot");
    }

    #[test]
    fn godot_bin_falls_back_to_default_when_unset() {
        let td = TestDir::new("godot_bin_default");
        td.write(
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        td.write("project.godot", "");
        let env_empty = EnvVars {
            godot4_bin: Some(String::new()),
            godot_bin: Some(String::new()),
        };
        let cfg = resolve_run_config(&RunArgs::default(), &td.path, &env_empty).unwrap();
        assert_eq!(cfg.godot_bin, "godot");
    }

    #[test]
    fn godot_project_auto_detect_order() {
        let td = TestDir::new("auto_detect");
        td.write(
            "rust/Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        // Only `.` exists initially
        td.write("rust/project.godot", "");
        let rust_dir = td.path.join("rust");
        let cfg = resolve_run_config(&RunArgs::default(), &rust_dir, &EnvVars::default()).unwrap();
        assert_eq!(cfg.godot_project, normalize_path(&rust_dir));

        // Add `./tests/godot` -> wins over `.`
        td.write("rust/tests/godot/project.godot", "");
        let cfg = resolve_run_config(&RunArgs::default(), &rust_dir, &EnvVars::default()).unwrap();
        assert_eq!(
            cfg.godot_project,
            normalize_path(&rust_dir.join("tests/godot"))
        );

        // Add `./godot` -> wins over `./tests/godot`
        td.write("rust/godot/project.godot", "");
        let cfg = resolve_run_config(&RunArgs::default(), &rust_dir, &EnvVars::default()).unwrap();
        assert_eq!(cfg.godot_project, normalize_path(&rust_dir.join("godot")));

        // Add `../godot` -> wins over `./godot`
        td.write("godot/project.godot", "");
        let cfg = resolve_run_config(&RunArgs::default(), &rust_dir, &EnvVars::default()).unwrap();
        assert_eq!(cfg.godot_project, normalize_path(&td.path.join("godot")));
    }

    #[test]
    fn metadata_godot_project_resolves_relative_to_cargo_toml() {
        let td = TestDir::new("meta_project");
        td.write(
            "crate_dir/Cargo.toml",
            r#"
[package]
name = "demo"
version = "0.1.0"

[package.metadata.heckler]
godot_project = "../custom_godot"
scene = "res://runner.tscn"
runner_class = "MyRunner"
"#,
        );
        td.write("crate_dir/src/lib.rs", "");
        td.write("custom_godot/project.godot", "");

        // Running from nested `crate_dir/src` discovers `crate_dir/Cargo.toml` upward.
        let nested = td.path.join("crate_dir/src");
        let cfg = resolve_run_config(&RunArgs::default(), &nested, &EnvVars::default()).unwrap();
        assert_eq!(
            cfg.godot_project,
            normalize_path(&td.path.join("custom_godot"))
        );
        assert_eq!(cfg.scene.as_deref(), Some("res://runner.tscn"));
        assert_eq!(cfg.runner_class, "MyRunner");
    }

    #[test]
    fn missing_project_godot_returns_actionable_error() {
        let td = TestDir::new("missing_project");
        td.write(
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );

        let err =
            resolve_run_config(&RunArgs::default(), &td.path, &EnvVars::default()).unwrap_err();
        assert!(err.contains("--godot-project"));
        assert!(err.contains("[package.metadata.heckler]"));
    }

    #[test]
    fn smart_feature_resolution() {
        let td = TestDir::new("features");
        td.write("godot/project.godot", "");

        // 1. Crate WITH `[features] itest = []` -> auto-enables "itest"
        td.write(
            "Cargo.toml",
            r#"
[package]
name = "game"
version = "0.1.0"

[features]
itest = []
"#,
        );
        let cfg = resolve_run_config(&RunArgs::default(), &td.path, &EnvVars::default()).unwrap();
        assert_eq!(cfg.feature.as_deref(), Some("itest"));

        // `--no-feature` disables it
        let cfg = resolve_run_config(
            &RunArgs {
                no_feature: true,
                ..Default::default()
            },
            &td.path,
            &EnvVars::default(),
        )
        .unwrap();
        assert_eq!(cfg.feature, None);

        // `--feature custom` overrides it
        let cfg = resolve_run_config(
            &RunArgs {
                feature: Some("custom".into()),
                ..Default::default()
            },
            &td.path,
            &EnvVars::default(),
        )
        .unwrap();
        assert_eq!(cfg.feature.as_deref(), Some("custom"));

        // 2. Metadata `feature = ""` disables `--features` even when `itest` exists
        td.write(
            "Cargo.toml",
            r#"
[package]
name = "game"
version = "0.1.0"

[features]
itest = []

[package.metadata.heckler]
feature = ""
"#,
        );
        let cfg = resolve_run_config(&RunArgs::default(), &td.path, &EnvVars::default()).unwrap();
        assert_eq!(cfg.feature, None);

        // 3. Crate WITHOUT `itest` feature -> None
        td.write(
            "Cargo.toml",
            r#"
[package]
name = "dedicated-tests"
version = "0.1.0"
"#,
        );
        let cfg = resolve_run_config(&RunArgs::default(), &td.path, &EnvVars::default()).unwrap();
        assert_eq!(cfg.feature, None);
    }

    #[test]
    fn workspace_metadata_fallback_and_package_member_lookup() {
        let td = TestDir::new("workspace");
        td.write(
            "Cargo.toml",
            r#"
[workspace]
members = ["crates/game"]

[workspace.metadata.heckler]
godot_bin = "ws-godot"
runner_class = "WsRunner"
"#,
        );
        td.write(
            "crates/game/Cargo.toml",
            r#"
[package]
name = "my-game"
version = "0.1.0"

[features]
itest = []
"#,
        );
        td.write("crates/godot/project.godot", "");

        // Running from workspace root with `-p my-game` finds member's features and `../godot`
        let args = RunArgs {
            package: Some("my-game".into()),
            ..Default::default()
        };
        let cfg = resolve_run_config(&args, &td.path, &EnvVars::default()).unwrap();
        assert_eq!(cfg.feature.as_deref(), Some("itest"));
        assert_eq!(cfg.godot_bin, "ws-godot");
        assert_eq!(cfg.runner_class, "WsRunner");
        assert_eq!(
            cfg.godot_project,
            normalize_path(&td.path.join("crates/godot"))
        );

        // Running from inside the member crate also inherits `[workspace.metadata.heckler]`
        let member_dir = td.path.join("crates/game");
        let cfg =
            resolve_run_config(&RunArgs::default(), &member_dir, &EnvVars::default()).unwrap();
        assert_eq!(cfg.godot_bin, "ws-godot");
        assert_eq!(cfg.runner_class, "WsRunner");
    }

    #[test]
    fn no_build_works_without_cargo_toml_when_godot_project_given() {
        let td = TestDir::new("no_build_only");
        td.write("game/project.godot", "");

        let args = RunArgs {
            no_build: true,
            godot_project: Some(PathBuf::from("game")),
            ..Default::default()
        };
        let cfg = resolve_run_config(&args, &td.path, &EnvVars::default()).unwrap();
        assert_eq!(cfg.manifest_path, None);
        assert_eq!(cfg.godot_project, normalize_path(&td.path.join("game")));
    }

    #[test]
    fn init_config_resolves_project_and_runner_class() {
        let td = TestDir::new("init_cfg");
        td.write(
            "Cargo.toml",
            r#"
[package]
name = "demo"
version = "0.1.0"

[package.metadata.heckler]
runner_class = "MetaRunner"
"#,
        );
        td.write("godot/project.godot", "");

        let cfg = resolve_init_config(&InitArgs::default(), &td.path).unwrap();
        assert_eq!(cfg.runner_class, "MetaRunner");
        assert_eq!(cfg.godot_project, normalize_path(&td.path.join("godot")));
    }

    #[test]
    fn normalize_path_collapses_dots() {
        let p = normalize_path(Path::new("/a/b/./c/../d"));
        assert_eq!(p, PathBuf::from("/a/b/d"));
    }

    #[test]
    fn suppress_godot_print_metadata_resolution() {
        let td = TestDir::new("suppress_godot_print");
        td.write(
            "Cargo.toml",
            r#"
[workspace]
members = ["crates/a", "crates/b"]

[workspace.metadata.heckler]
suppress_godot_print = true
"#,
        );
        td.write(
            "crates/a/Cargo.toml",
            r#"
[package]
name = "crate-a"
version = "0.1.0"
"#,
        );
        td.write(
            "crates/b/Cargo.toml",
            r#"
[package]
name = "crate-b"
version = "0.1.0"

[package.metadata.heckler]
suppress_godot_print = false
"#,
        );
        td.write("godot/project.godot", "");

        // Inherits `suppress_godot_print = true` from workspace metadata.
        let cfg_a = resolve_run_config(
            &RunArgs::default(),
            &td.path.join("crates/a"),
            &EnvVars::default(),
        )
        .unwrap();
        assert!(cfg_a.suppress_godot_print);

        // Package-level `suppress_godot_print = false` overrides workspace `true`.
        let cfg_b = resolve_run_config(
            &RunArgs::default(),
            &td.path.join("crates/b"),
            &EnvVars::default(),
        )
        .unwrap();
        assert!(!cfg_b.suppress_godot_print);

        // Standalone package with `suppress_godot_print = true`.
        let td2 = TestDir::new("suppress_godot_print_pkg");
        td2.write(
            "Cargo.toml",
            r#"
[package]
name = "demo"
version = "0.1.0"

[package.metadata.heckler]
suppress_godot_print = true
"#,
        );
        td2.write("godot/project.godot", "");
        let cfg_pkg =
            resolve_run_config(&RunArgs::default(), &td2.path, &EnvVars::default()).unwrap();
        assert!(cfg_pkg.suppress_godot_print);

        // Defaults to false when omitted.
        let td3 = TestDir::new("suppress_godot_print_default");
        td3.write(
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        td3.write("godot/project.godot", "");
        let cfg_default =
            resolve_run_config(&RunArgs::default(), &td3.path, &EnvVars::default()).unwrap();
        assert!(!cfg_default.suppress_godot_print);
    }
}
