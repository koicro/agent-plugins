//! どのファイルが実装で、どのファイルがテストか。

use globset::{Glob, GlobSet, GlobSetBuilder};

pub struct Scope {
    implementation: GlobSet,
    tests: GlobSet,
}

impl Scope {
    /// glob はプロジェクトのディレクトリからの相対パスに対して評価する。
    pub fn new(implementation: &[String], tests: &[String]) -> Result<Scope, String> {
        Ok(Scope {
            implementation: build(implementation)?,
            tests: build(tests)?,
        })
    }

    /// 実装の glob に一致し、テストの glob に一致しない。
    pub fn is_implementation(&self, path: &str) -> bool {
        self.implementation.is_match(path) && !self.tests.is_match(path)
    }

    pub fn is_test(&self, path: &str) -> bool {
        self.tests.is_match(path)
    }
}

fn build(globs: &[String]) -> Result<GlobSet, String> {
    let mut builder = GlobSetBuilder::new();
    for g in globs {
        builder.add(Glob::new(g).map_err(|e| format!("glob {g} が正しくない ({e})"))?);
    }
    builder.build().map_err(|e| e.to_string())
}
