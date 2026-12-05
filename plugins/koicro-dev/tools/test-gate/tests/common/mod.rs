//! 一時的な git リポジトリに小さなプロジェクトを作り、test-gate を実行する道具。

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Repo {
    root: PathBuf,
}

impl Repo {
    /// `files` を置いて base のコミットを作り、`base` という名前のブランチにする。
    pub fn new(files: &[(&str, &str)]) -> Repo {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("test-gate-e2e-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let repo = Repo { root };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo.git(&["config", "user.name", "test"]);
        // 実行する環境の git の設定(コミットの署名など)に左右されないようにする
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.commit(files);
        repo.git(&["branch", "base"]);
        repo
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    pub fn write(&self, file: &str, content: &str) {
        let path = self.root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn commit(&self, files: &[(&str, &str)]) {
        for (f, c) in files {
            self.write(f, c);
        }
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "commit"]);
    }

    /// `project`(リポジトリからの相対パス)で、`check` を base に対して実行する。
    pub fn check(&self, check: &str, project: &str) -> Output {
        self.run(&[check, "--project", project, "--base", "base"])
    }

    /// リポジトリのルートで、test-gate を `args` で実行する。
    pub fn run(&self, args: &[&str]) -> Output {
        self.run_with_env(args, &[])
    }

    /// 環境変数 `env` を足して、test-gate を `args` で実行する。
    pub fn run_with_env(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_test-gate"))
            .args(args)
            .envs(env.iter().copied())
            .current_dir(&self.root)
            .output()
            .unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn report(out: &Output) -> String {
    format!(
        "{}\n{}{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

/// 終了コードを確かめる。0 は違反なし、1 は違反あり。
pub fn assert_exit(out: &Output, code: i32) {
    assert_eq!(out.status.code(), Some(code), "{}", report(out));
}

pub fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}
