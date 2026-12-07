use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_SCRIPT_COUNTER: AtomicU64 = AtomicU64::new(0);

/// RAII guard for a temporary GDScript bootstrap file removed automatically on drop.
#[derive(Debug)]
pub struct TempScript {
    path: PathBuf,
}

impl TempScript {
    /// Creates a unique temporary `.gd` bootstrap script in `std::env::temp_dir()`.
    pub fn create(runner_class: &str) -> io::Result<Self> {
        Self::create_in(&std::env::temp_dir(), runner_class)
    }

    /// Creates a unique temporary `.gd` bootstrap script inside `dir`.
    pub fn create_in(dir: &Path, runner_class: &str) -> io::Result<Self> {
        let content = render_bootstrap_script(runner_class);
        let pid = std::process::id();

        for _ in 0..1024 {
            let counter = TEMP_SCRIPT_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!("gd_heckler_bootstrap_{pid}_{counter}.gd"));
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    if let Err(err) = file.write_all(content.as_bytes()) {
                        let _ = fs::remove_file(&path);
                        return Err(err);
                    }
                    return Ok(Self { path });
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }

        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "failed to allocate a unique temporary bootstrap script path",
        ))
    }

    /// Returns the filesystem path to the temporary `.gd` script.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempScript {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Escapes a string for embedding inside a GDScript or `.tscn` double-quoted literal.
pub fn escape_string_literal(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

/// Renders the temporary `SceneTree` bootstrap GDScript that instantiates `runner_class`.
pub fn render_bootstrap_script(runner_class: &str) -> String {
    let escaped = escape_string_literal(runner_class);
    format!(
        "extends SceneTree\n\
         \n\
         func _initialize() -> void:\n\
         \tvar runner = ClassDB.instantiate(\"{escaped}\")\n\
         \tif runner == null:\n\
         \t\tpush_error(\"gd-heckler: failed to instantiate class '{escaped}'. Ensure your GDExtension is built with the test feature and registered in .godot/extension_list.cfg.\")\n\
         \t\tquit(2)\n\
         \t\treturn\n\
         \troot.add_child(runner)\n"
    )
}

/// Renders the minimal 3-line `runner.tscn` scene for Godot Editor (F6) runs.
pub fn render_runner_scene(runner_class: &str) -> String {
    let escaped = escape_string_literal(runner_class);
    format!(
        "[gd_scene format=3]\n\
         \n\
         [node name=\"{escaped}\" type=\"{escaped}\"]\n"
    )
}

/// Writes `runner.tscn` inside `godot_project`, refusing to overwrite unless `force` is true.
pub fn write_runner_scene(
    godot_project: &Path,
    runner_class: &str,
    force: bool,
) -> Result<PathBuf, String> {
    let target = godot_project.join("runner.tscn");
    if target.exists() && !force {
        return Err(format!(
            "`{}` already exists (pass `--force` to overwrite)",
            target.display()
        ));
    }

    let content = render_runner_scene(runner_class);
    fs::write(&target, content)
        .map_err(|e| format!("failed to write `{}`: {e}", target.display()))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_expected_bootstrap_gdscript() {
        let script = render_bootstrap_script("HecklerRunner");
        let expected = "\
extends SceneTree

func _initialize() -> void:
\tvar runner = ClassDB.instantiate(\"HecklerRunner\")
\tif runner == null:
\t\tpush_error(\"gd-heckler: failed to instantiate class 'HecklerRunner'. Ensure your GDExtension is built with the test feature and registered in .godot/extension_list.cfg.\")
\t\tquit(2)
\t\treturn
\troot.add_child(runner)
";
        assert_eq!(script, expected);
    }

    #[test]
    fn escapes_special_characters_in_runner_class() {
        let script = render_bootstrap_script("My\"Class\\Name");
        assert!(script.contains(r#"ClassDB.instantiate("My\"Class\\Name")"#));
        let scene = render_runner_scene("My\"Class\\Name");
        assert!(scene.contains(r#"[node name="My\"Class\\Name" type="My\"Class\\Name"]"#));
    }

    #[test]
    fn temp_script_creates_unique_files_and_cleans_up_on_drop() {
        let dir = std::env::temp_dir().join(format!(
            "cargo_heckler_bootstrap_test_{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();

        let (p1, p2) = {
            let s1 = TempScript::create_in(&dir, "HecklerRunner").unwrap();
            let s2 = TempScript::create_in(&dir, "CustomRunner").unwrap();
            assert_ne!(s1.path(), s2.path());
            assert!(s1.path().is_file());
            assert!(s2.path().is_file());
            let content = fs::read_to_string(s2.path()).unwrap();
            assert!(content.contains("ClassDB.instantiate(\"CustomRunner\")"));
            (s1.path().to_path_buf(), s2.path().to_path_buf())
        };

        assert!(!p1.exists(), "temp script 1 should be deleted on drop");
        assert!(!p2.exists(), "temp script 2 should be deleted on drop");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_runner_scene_respects_force_flag() {
        let dir =
            std::env::temp_dir().join(format!("cargo_heckler_init_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let path = write_runner_scene(&dir, "HecklerRunner", false).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[gd_scene format=3]\n\n[node name=\"HecklerRunner\" type=\"HecklerRunner\"]\n"
        );

        // Second call without --force fails
        let err = write_runner_scene(&dir, "OtherRunner", false).unwrap_err();
        assert!(err.contains("--force"));

        // With --force overwrites
        let path2 = write_runner_scene(&dir, "OtherRunner", true).unwrap();
        assert_eq!(path2, path);
        assert_eq!(
            fs::read_to_string(&path2).unwrap(),
            "[gd_scene format=3]\n\n[node name=\"OtherRunner\" type=\"OtherRunner\"]\n"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
