use std::future::Future;
use std::pin::Pin;

use crate::context::TestContext;

/// Boxed future returned by async `#[gdtest]` functions.
pub type BoxFuture = Pin<Box<dyn Future<Output = Result<(), String>> + 'static>>;

/// Function pointer representing either a synchronous or asynchronous test body.
#[derive(Copy, Clone, Debug)]
pub enum TestFn {
    Sync(fn(TestContext) -> Result<(), String>),
    Async(fn(TestContext) -> BoxFuture),
}

/// Panic expectation for a test case.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ShouldPanic {
    No,
    Yes,
    YesWithMessage(&'static str),
}

/// Ignore specification for a test case.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IgnoreSpec {
    No,
    Yes,
    YesWithReason(&'static str),
}

impl IgnoreSpec {
    /// Returns `true` if the test is marked as ignored.
    pub const fn is_ignored(self) -> bool {
        !matches!(self, Self::No)
    }

    /// Returns the optional ignore reason, if one was specified.
    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::YesWithReason(reason) => Some(reason),
            Self::No | Self::Yes => None,
        }
    }
}

/// Metadata and entry point for a single test registered via `#[gdtest]`.
#[derive(Copy, Clone, Debug)]
pub struct TestCase {
    pub name: &'static str,
    pub module_path: &'static str,
    pub file: &'static str,
    pub line: u32,
    pub ignored: IgnoreSpec,
    pub focused: bool,
    pub should_panic: ShouldPanic,
    pub scene: Option<&'static str>,
    pub tags: &'static [&'static str],
    pub timeout_secs: Option<f64>,
    pub allow_orphans: bool,
    pub func: TestFn,
}

impl TestCase {
    /// Returns the qualified display name (`module_path::name`, or `name` if `module_path` is empty).
    pub fn full_name(&self) -> String {
        if self.module_path.is_empty() {
            self.name.to_string()
        } else {
            format!("{}::{}", self.module_path, self.name)
        }
    }

    /// Returns the deterministic sort key `(file, line, name)`.
    pub const fn sort_key(&self) -> (&'static str, u32, &'static str) {
        (self.file, self.line, self.name)
    }

    /// Returns `true` if this test is ignored.
    pub const fn is_ignored(&self) -> bool {
        self.ignored.is_ignored()
    }

    /// Returns the ignore reason if specified.
    pub const fn ignore_reason(&self) -> Option<&'static str> {
        self.ignored.reason()
    }
}

inventory::collect!(TestCase);

/// Collects all registered [`TestCase`]s sorted deterministically by `(file, line, name)`.
pub fn collect_tests() -> Vec<&'static TestCase> {
    let mut tests: Vec<&'static TestCase> = inventory::iter::<TestCase>().collect();
    tests.sort_by_key(|t| t.sort_key());
    tests
}

/// Trait converting the return value of a `#[gdtest]` function into `Result<(), String>`.
pub trait IntoTestResult {
    fn into_test_result(self) -> Result<(), String>;
}

impl IntoTestResult for () {
    fn into_test_result(self) -> Result<(), String> {
        Ok(())
    }
}

impl<E: std::fmt::Debug> IntoTestResult for Result<(), E> {
    fn into_test_result(self) -> Result<(), String> {
        self.map_err(|e| format!("{e:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_sync(_ctx: TestContext) -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn full_name_formats_with_and_without_module_path() {
        let with_mod = TestCase {
            name: "my_test",
            module_path: "my_crate::physics",
            file: "src/physics.rs",
            line: 10,
            ignored: IgnoreSpec::No,
            focused: false,
            should_panic: ShouldPanic::No,
            scene: None,
            tags: &[],
            timeout_secs: None,
            allow_orphans: false,
            func: TestFn::Sync(dummy_sync),
        };
        assert_eq!(with_mod.full_name(), "my_crate::physics::my_test");

        let without_mod = TestCase {
            module_path: "",
            ..with_mod
        };
        assert_eq!(without_mod.full_name(), "my_test");
    }

    #[test]
    fn into_test_result_handles_unit_and_result() {
        assert_eq!(().into_test_result(), Ok(()));
        assert_eq!(Ok::<(), &str>(()).into_test_result(), Ok(()));
        assert_eq!(
            Err::<(), &str>("boom").into_test_result(),
            Err("\"boom\"".to_string())
        );
    }

    #[test]
    fn deterministic_sorting_by_file_line_name() {
        let a = TestCase {
            name: "b_test",
            module_path: "m",
            file: "b.rs",
            line: 5,
            ignored: IgnoreSpec::No,
            focused: false,
            should_panic: ShouldPanic::No,
            scene: None,
            tags: &[],
            timeout_secs: None,
            allow_orphans: false,
            func: TestFn::Sync(dummy_sync),
        };
        let b = TestCase {
            name: "a_test",
            file: "a.rs",
            line: 20,
            ..a
        };
        let c = TestCase {
            name: "c_test",
            file: "a.rs",
            line: 10,
            ..a
        };
        let mut list = [&a, &b, &c];
        list.sort_by_key(|t| t.sort_key());
        assert_eq!(list.map(|t| t.name), ["c_test", "a_test", "b_test"]);
    }
}
