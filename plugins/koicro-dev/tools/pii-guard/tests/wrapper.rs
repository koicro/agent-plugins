//! hooks/pii-guard.sh のテスト(POSIX シェルが要る)
#![cfg(unix)]

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn plugin_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

/// cargo を含まない PATH(ビルドできない環境を作る)。ラッパーが使う道具だけを並べる。
/// テストは並列に動くため、全部のリンクを作り終えてから、どのテストにも渡す
fn tools_path() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("pii-guard-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for tool in [
            "sh", "cat", "grep", "head", "find", "uname", "cksum", "cut", "mkdir", "mv", "rm",
            "dirname", "chmod",
        ] {
            if let Some(src) = ["/usr/bin", "/bin"]
                .iter()
                .map(|d| PathBuf::from(d).join(tool))
                .find(|p| p.exists())
            {
                let _ = std::os::unix::fs::symlink(src, dir.join(tool));
            }
        }
        dir
    })
    .clone()
}

fn run_wrapper(mode: &str, input: &str, env: &[(&str, &str)]) -> Out {
    let mut c = Command::new(plugin_root().join("hooks/pii-guard.sh"));
    c.arg(mode)
        .env_clear()
        .env("PATH", tools_path())
        .env("CLAUDE_PLUGIN_ROOT", plugin_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let o = child.wait_with_output().unwrap();
    Out {
        code: o.status.code().unwrap(),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pii-guard-wrap-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const MISSING: &str = "/nonexistent/pii-guard";

#[test]
fn unrelated_commands_need_no_binary_even_if_other_fields_mention_a_client() {
    let inputs = [
        // 作業ディレクトリに mysql を含む
        r#"{"tool_name":"Bash","tool_input":{"command":"ls -la"},"cwd":"/work/mysql-tools"}"#,
        // 出力に mysql2 を含む(PostToolUse)
        r#"{"tool_name":"Bash","tool_input":{"command":"npm ls"},"tool_response":{"stdout":"mysql2@3.0.0","stderr":""}}"#,
        // 出力に "command":"psql" という文字列を含む
        r#"{"tool_name":"Bash","tool_input":{"command":"cat a.json"},"tool_response":{"stdout":"{\"command\":\"psql\"}","stderr":""}}"#,
    ];
    for input in inputs {
        for mode in ["pre", "post"] {
            let o = run_wrapper(mode, input, &[("PII_GUARD_BIN", MISSING)]);
            assert_eq!(
                (o.code, o.stdout.as_str()),
                (0, ""),
                "{mode} {input} {}",
                o.stderr
            );
        }
    }
}

#[test]
fn client_commands_need_the_binary_and_fail_closed_without_it() {
    for input in [
        r#"{"tool_name":"Bash","tool_input":{"command":"psql -c 'select 1'"}}"#,
        r#"{"tool_name":"Bash","tool_input":{"command":"echo \"x\" | mysql -e 'select 1'","description":"d"}}"#,
        // command の前に別のキーがあっても拾う
        r#"{"tool_name":"Bash","tool_input":{"description":"d","command":"psql -c 'select 1'"}}"#,
    ] {
        let o = run_wrapper("pre", input, &[("PII_GUARD_BIN", MISSING)]);
        assert_eq!(o.code, 2, "{input}");
    }
}

#[test]
fn client_commands_reach_the_binary_when_it_is_given() {
    let bin = env!("CARGO_BIN_EXE_pii-guard");
    let input = r#"{"tool_name":"Bash","tool_input":{"command":"psql -c 'SELECT email FROM users LIMIT 1'"}}"#;
    let o = run_wrapper("pre", input, &[("PII_GUARD_BIN", bin)]);
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert!(
        o.stdout.contains("\"permissionDecision\":\"deny\""),
        "{}",
        o.stdout
    );
}

#[test]
fn fallback_data_dir_is_private_and_unsafe_dirs_are_refused() {
    let home = tmp("home");
    let cache = home.join(".cache");
    std::fs::create_dir_all(&cache).unwrap();
    let input = r#"{"tool_name":"Bash","tool_input":{"command":"psql -c 'select 1'"}}"#;
    let env = [("HOME", home.to_str().unwrap())];

    // 共有の /tmp ではなく、HOME の下を使い、他の利用者が書き込めない権限で作る。
    // cargo が無い環境なので、ビルドの段階で止まる
    let o = run_wrapper("pre", input, &env);
    assert_eq!(o.code, 2);
    let dir = cache.join("koicro-dev-data");
    assert!(dir.is_dir(), "{}", o.stderr);
    assert_eq!(
        std::fs::metadata(&dir).unwrap().permissions().mode() & 0o022,
        0
    );

    // 他の利用者が書き込める場所は使わない
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
    let o = run_wrapper("pre", input, &env);
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("書き込める"), "{}", o.stderr);

    // 記号リンクも使わない
    std::fs::remove_dir(&dir).unwrap();
    let real = home.join("real");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &dir).unwrap();
    let o = run_wrapper("pre", input, &env);
    assert_eq!(o.code, 2);
    assert!(
        o.stderr.contains("書き込める") || o.stderr.contains("所有でない"),
        "{}",
        o.stderr
    );
    std::fs::remove_dir_all(&home).unwrap();
}

fn write_exe(path: &std::path::Path, body: &str) {
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn ensure_makes_shims_that_redact_and_keep_the_exit_code() {
    let root = tmp("shim");
    let data = root.join("data");
    let envfile = root.join("envfile");
    let fake = root.join("fake");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&fake).unwrap();
    // 元の psql の代わり。引数をそのまま出し、個人情報の形の値を含むエラーで終わる
    write_exe(
        &fake.join("psql"),
        "#!/bin/sh\nprintf 'args:'; for a in \"$@\"; do printf '[%s]' \"$a\"; done; echo\n\
         echo 'Key (email)=(taro@corp.co.jp) already exists.' >&2\nexit 3\n",
    );
    let bin = env!("CARGO_BIN_EXE_pii-guard");
    let env = [
        ("PII_GUARD_BIN", bin),
        ("CLAUDE_PLUGIN_DATA", data.to_str().unwrap()),
        ("CLAUDE_ENV_FILE", envfile.to_str().unwrap()),
    ];
    let o = run_wrapper("ensure", "", &env);
    assert_eq!(o.code, 0, "{}", o.stderr);

    // PATH の先頭に shim を置く行が書かれる。ensure は失敗しても 0 で終わるため、
    // 書かれていないときは、出力から原因が分かるようにする
    assert!(
        envfile.exists(),
        "ensure が環境変数のファイルを書かなかった\nstdout={}\nstderr={}",
        o.stdout,
        o.stderr
    );
    let line = std::fs::read_to_string(&envfile).unwrap();
    assert!(
        line.starts_with("export PATH='") && line.contains("/shims-"),
        "{line}"
    );
    let shims = std::fs::read_dir(&data)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("shims-")
        })
        .unwrap();
    for n in [
        "psql",
        "mysql",
        "mariadb",
        "pg_dump",
        "pg_dumpall",
        "mysqldump",
        "mariadb-dump",
    ] {
        assert!(shims.join(n).exists(), "{n}");
    }

    // shim 経由で呼ぶと、元の psql が実行され、出力が伏せ字になり、終了コードが保たれる
    let path = format!(
        "{}:{}:{}",
        shims.display(),
        fake.display(),
        tools_path().display()
    );
    let out = Command::new(shims.join("psql"))
        .args(["-c", "select 'a b'", "it's"])
        .env_clear()
        .env("PATH", &path)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "args:[-c][select 'a b'][it's]\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "Key (email)=([REDACTED:email]) already exists.\n"
    );

    // 元の実行ファイルが PATH にないときは 127 で、shim 自身を呼び続けない
    let out = Command::new(shims.join("mysql"))
        .env_clear()
        .env(
            "PATH",
            format!("{}:{}", shims.display(), tools_path().display()),
        )
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(127));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn ensure_without_env_file_still_makes_shims_and_fails_closed_without_binary() {
    let root = tmp("shim2");
    let o = run_wrapper(
        "ensure",
        "",
        &[
            ("PII_GUARD_BIN", env!("CARGO_BIN_EXE_pii-guard")),
            ("CLAUDE_PLUGIN_DATA", root.to_str().unwrap()),
        ],
    );
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert!(std::fs::read_dir(&root).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("shims-")
    }));
    // バイナリがないとき、ensure は止めずに、使えないことを知らせる
    let o = run_wrapper(
        "ensure",
        "",
        &[
            ("PII_GUARD_BIN", MISSING),
            ("CLAUDE_PLUGIN_DATA", root.to_str().unwrap()),
        ],
    );
    assert_eq!(o.code, 0);
    assert!(o.stdout.contains("使えない"), "{}", o.stdout);
    std::fs::remove_dir_all(&root).unwrap();
}
