//! 外部のコマンド(git、各言語の道具)の実行と、一時的なディレクトリ。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

/// コマンドを実行し、標準出力を返す。終了コードが 0 でなければエラー。
pub fn run(cmd: &mut Command) -> Result<String, String> {
    let out = output(cmd)?;
    if !out.status.success() {
        return Err(format!(
            "{cmd:?} が失敗した ({})\n{}{}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn output(cmd: &mut Command) -> Result<Output, String> {
    cmd.output()
        .map_err(|e| format!("{cmd:?} を実行できない ({e})"))
}

pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    run(Command::new("git")
        .args(["-c", "core.quotePath=false"])
        .args(args)
        .current_dir(dir))
}

/// シェルのコマンドを `dir` で、環境変数 `env` を足して実行する。終了コードは問わない。
pub fn shell(dir: &Path, command: &str, env: &[(&str, &OsStr)]) -> Result<Output, String> {
    let mut cmd = Command::new("sh");
    cmd.args(["-c", command]).current_dir(dir);
    for (k, v) in env {
        cmd.env(k, v);
    }
    output(&mut cmd)
}

/// 破棄するときに中身ごと消える一時的なディレクトリ。
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new() -> Result<TempDir, String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("test-gate-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{} を作れない ({e})", dir.display()))?;
        Ok(TempDir(dir))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 破棄するときに取り除かれる git の作業ツリー。
pub struct Worktree {
    repo: PathBuf,
    path: PathBuf,
}

impl Worktree {
    pub fn add(repo: &Path, path: PathBuf, rev: &str) -> Result<Worktree, String> {
        git(
            repo,
            &["worktree", "add", "--detach", &path.to_string_lossy(), rev],
        )?;
        Ok(Worktree {
            repo: repo.to_path_buf(),
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Worktree {
    fn drop(&mut self) {
        let _ = git(
            &self.repo,
            &[
                "worktree",
                "remove",
                "--force",
                &self.path.to_string_lossy(),
            ],
        );
    }
}
