use pii_guard::shell::{analyze, split_commands};
use pii_guard::sql::Dialect;

fn sqls(cmd: &str) -> Vec<(Dialect, String)> {
    analyze(cmd).sqls
}
fn problems(cmd: &str) -> usize {
    analyze(cmd).problems.len()
}

#[test]
fn psql_forms() {
    let one = [(Dialect::Postgres, "select 1".to_string())];
    for cmd in [
        r#"psql -c "select 1""#,
        "psql -c 'select 1'",
        "psql -c'select 1'",
        "psql --command='select 1'",
        "psql --command 'select 1'",
        "psql -h db -U app -d prod -c 'select 1'",
        "psql -Atc 'select 1'",
        "psql -d prod -At -c 'select 1' | head",
        "/usr/bin/psql -c 'select 1'",
        "docker exec db psql -U app -c 'select 1'",
        "bash -c \"psql -c 'select 1'\"",
        "ssh host \"psql -c 'select 1'\"",
        "PGPASSWORD=x psql -c 'select 1'",
        "cd /tmp && psql -c 'select 1'",
    ] {
        assert_eq!(sqls(cmd), one, "{cmd}");
        assert_eq!(problems(cmd), 0, "{cmd}");
    }
}

#[test]
fn psql_unverifiable_forms_are_problems() {
    for cmd in [
        "psql",
        "psql -d prod",
        "psql -f query.sql",
        "psql --file=query.sql",
        "echo 'select 1' | psql",
        "psql <<EOF\nselect 1\nEOF",
        "psql < query.sql",
        "psql -c \"select $COL from t\"",
        "psql -c \"$(cat q.sql)\"",
        "psql -c '\\copy users to stdout'",
        "psql -c '\\g'",
        "psql -c",
    ] {
        assert!(problems(cmd) >= 1, "{cmd}");
    }
}

#[test]
fn psql_harmless_forms() {
    assert_eq!(problems("psql --version"), 0);
    assert_eq!(problems("psql -l"), 0);
    assert_eq!(problems("psql -c '\\dt'"), 0);
    assert_eq!(problems("psql -c '\\d+ users'"), 0);
    assert!(sqls("psql -c '\\dt'").is_empty());
}

#[test]
fn mysql_forms() {
    let one = [(Dialect::MySql, "select 1".to_string())];
    for cmd in [
        "mysql -e 'select 1'",
        "mysql -e\"select 1\"",
        "mysql -uroot -h db -e 'select 1'",
        "mysql --execute='select 1'",
        "mysql --execute 'select 1'",
        "mysql -Bse 'select 1'",
        "mariadb -N -e 'select 1'",
        "kubectl exec pod -- mysql -e 'select 1'",
    ] {
        assert_eq!(sqls(cmd), one, "{cmd}");
        assert_eq!(problems(cmd), 0, "{cmd}");
    }
    for cmd in [
        "mysql",
        "mysql -u root db",
        "mysql < q.sql",
        "mysql -e \"select $X\"",
    ] {
        assert!(problems(cmd) >= 1, "{cmd}");
    }
    assert_eq!(problems("mysql --version"), 0);
}

#[test]
fn dump_tools() {
    assert_eq!(problems("pg_dump prod"), 1);
    assert_eq!(problems("pg_dump --schema-only prod"), 0);
    assert_eq!(problems("pg_dump -s prod"), 0);
    assert_eq!(problems("pg_dumpall -g"), 0);
    assert_eq!(problems("mysqldump prod"), 1);
    assert_eq!(problems("mysqldump --no-data prod"), 0);
    assert_eq!(problems("pgcli prod"), 1);
}

#[test]
fn unrelated_commands_are_ignored() {
    for cmd in [
        "ls -la",
        "git log --oneline",
        "echo psql",
        "grep mysql README.md",
        "cat psql.txt",
    ] {
        assert!(sqls(cmd).is_empty(), "{cmd}");
        assert_eq!(problems(cmd), 0, "{cmd}");
    }
}

#[test]
fn client_names_used_as_plain_arguments_are_not_calls() {
    for cmd in [
        "systemctl restart mysql",
        "sudo systemctl restart mysql",
        "sudo -u root service mysql status",
        "docker restart mysql",
        "docker logs mysql",
        "docker run -d --name db mysql",
        "git commit -m \"fix psql timeout\"",
        "brew services start mysql",
        "pkill mysql",
        "grep -r 'psql -c' docs",
    ] {
        let a = analyze(cmd);
        assert!(
            a.sqls.is_empty() && a.problems.is_empty() && !a.invoked,
            "{cmd}"
        );
    }
}

#[test]
fn calls_behind_executors_are_found() {
    let one = [(Dialect::Postgres, "select 1".to_string())];
    for cmd in [
        "find . -maxdepth 0 -exec psql -c 'select 1' {} +",
        "sudo -u postgres psql -c 'select 1'",
        "xargs psql -c 'select 1'",
        "ssh host psql -c 'select 1'",
        "ssh host \"psql -c 'select 1'\"",
        "docker exec -it db psql -c 'select 1'",
        "docker run --rm postgres:16 psql -h h -c 'select 1'",
        "kubectl exec pod -- psql -c 'select 1'",
        "eval \"psql -c 'select 1'\"",
        "sh -c \"psql -c 'select 1'\"",
        "env PGHOST=h psql -c 'select 1'",
    ] {
        assert_eq!(sqls(cmd), one, "{cmd}");
        assert!(analyze(cmd).invoked, "{cmd}");
    }
}

#[test]
fn scripts_that_embed_a_client_call_cannot_be_inspected() {
    for cmd in [
        "awk 'BEGIN{system(\"psql -c select\\ 1\")}'",
        "python3 -c \"import os; os.system('psql -c x')\"",
        "git -c alias.x='!psql -c x' x",
        "docker exec db sh -c '$PSQL -c x'",
        "$PSQL -c x",
    ] {
        assert!(problems(cmd) >= 1, "{cmd}");
    }
}

#[test]
fn heredoc_bodies_do_not_break_the_tokenizer_and_are_analyzed_when_executed() {
    let one = [(Dialect::Postgres, "select 1".to_string())];
    // 本文のアポストロフィで、後ろの呼び出しを見落とさない
    let cmd = "cat <<EOF >/dev/null\ndon't\nEOF\npsql -c 'select 1'";
    assert_eq!(sqls(cmd), one);
    let cmd = "cat <<'EOF'\nit's here\nEOF\npsql -c 'select 1'";
    assert_eq!(sqls(cmd), one);
    let cmd = "cat <<-EOF\n\tdon't\n\tEOF\npsql -c 'select 1'";
    assert_eq!(sqls(cmd), one);
    let cmd = "cat <<A <<B\nx's\nA\ny's\nB\npsql -c 'select 1'";
    assert_eq!(sqls(cmd), one);
    // パイプの先に続く呼び出しも見つかる
    let cmd = "cat <<EOF | psql -c 'select 1'\nbody's\nEOF";
    assert_eq!(sqls(cmd), one);
    // 文字として渡すだけの本文は、クライアント名を含んでいても呼び出しではない
    assert_eq!(problems("cat <<EOF\npsql -f x.sql\nEOF"), 0);
    assert_eq!(problems("cat <<'EOF'\npsql -c $(x)\nEOF"), 0);
    // シェルや ssh に渡す本文は、コマンドとして実行される
    assert_eq!(sqls("bash <<EOF\npsql -c 'select 1'\nEOF"), one);
    assert_eq!(sqls("ssh host <<'EOF'\npsql -c 'select 1'\nEOF"), one);
    assert!(problems("bash <<EOF\npsql -f q.sql\nEOF") >= 1);
    // 引用符のない区切りの本文の $(...) は実行される
    assert_eq!(sqls("cat <<EOF\n$(psql -c 'select 1')\nEOF"), one);
    // 区切りが見つからなくても、止まらずに最後まで読む
    assert_eq!(sqls("cat <<EOF\nno end\n"), []);
    // ヒアストリングは、ヒアドキュメントではない
    assert!(problems("psql <<< 'select 1'") >= 1);
}

#[test]
fn nesting_limit_fails_closed() {
    let deep = "sh -c \"sh -c \\\"sh -c \\\\\\\"sh -c 'psql -c select\\\\ 1'\\\\\\\"\\\"\"";
    // 深すぎる入れ子は検査できないため問題になる
    assert!(problems(deep) >= 1 || !sqls(deep).is_empty());
}

#[test]
fn splitting() {
    let c = split_commands("a b | c 'd e' ; f \"g $h\" && i");
    let words: Vec<Vec<&str>> = c
        .iter()
        .map(|c| c.words.iter().map(|w| w.text.as_str()).collect())
        .collect();
    assert_eq!(
        words,
        [
            vec!["a", "b"],
            vec!["c", "d e"],
            vec!["f", "g $h"],
            vec!["i"]
        ]
    );
    assert!(c[2].words[1].expands);
    assert!(!c[1].words[1].expands);
}

#[test]
fn user_and_group_names_are_not_client_calls() {
    for cmd in [
        "chown mysql /var/lib/mysql",
        "chown -R mysql:mysql /var/lib/mysql",
        "chgrp mysql /var/lib/mysql",
        "id mysql",
        "su mysql",
        "su - mysql",
        "su mysql -s /bin/sh -c \"mariadbd --datadir=/x\"",
        "su -s /bin/sh -c \"mariadbd --datadir=/x\" mysql",
        "runuser -u mysql -- mariadbd --datadir=/x",
        "runuser -l mysql -c 'mariadbd --datadir=/x'",
        "sudo -u mysql mariadbd --datadir=/x",
        "doas -u mysql mariadbd --datadir=/x",
    ] {
        let a = analyze(cmd);
        assert!(!a.invoked && a.problems.is_empty(), "{cmd}");
    }
}

#[test]
fn clients_run_as_another_user_are_still_checked() {
    let one = [(Dialect::MySql, "select 1".to_string())];
    for cmd in [
        "sudo -u mysql mysql -e 'select 1'",
        "doas -u app mysql -e 'select 1'",
        "su mysql -c \"mysql -e 'select 1'\"",
        "su -c \"mysql -e 'select 1'\" mysql",
        "runuser -u mysql -- mysql -e 'select 1'",
        "runuser -l app -c \"mysql -e 'select 1'\"",
    ] {
        assert_eq!(sqls(cmd), one, "{cmd}");
        assert!(analyze(cmd).needs_wrap, "{cmd}");
    }
}
