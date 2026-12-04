//! Bash のコマンド文字列から、データベースのクライアントの呼び出しと、渡される SQL を取り出す。
//! 取り出せない形(標準入力、ファイル、変数の展開)は、検査できないため問題として報告する。

use crate::sql::Dialect;
use regex::Regex;
use std::sync::LazyLock;

static CLIENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(psql|mysql|mariadb|pg_dump|pg_dumpall|pgcli|mycli)").unwrap()
});

/// コマンド文字列がデータベースのクライアントに触れていそうか(広めの判定)
pub fn mentions_db_client(cmd: &str) -> bool {
    CLIENT_RE.is_match(cmd)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    /// 変数、コマンド置換などの展開を含む(値を静的に決められない)
    pub expands: bool,
}

#[derive(Debug, Default, Clone)]
pub struct Cmd {
    pub words: Vec<Word>,
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub sqls: Vec<(Dialect, String)>,
    pub problems: Vec<String>,
}

const MAX_DEPTH: usize = 3;

/// 引数のクライアント名を実行しない(表示、検索、編集、パッケージの操作など)コマンド
const TEXT_ONLY: &[&str] = &[
    "echo", "printf", "grep", "egrep", "fgrep", "rg", "cat", "which", "whereis", "type", "man",
    "ls", "head", "tail", "less", "more", "git", "brew", "apt", "apt-get", "dnf", "yum", "pip",
    "pip3", "npm", "pnpm", "yarn", "find", "sed", "awk", "wc", "diff", "cp", "mv", "rm", "touch",
    "mkdir", "vim", "nano", "code", "open", "tar", "unzip", "curl", "wget",
];

pub fn analyze(command: &str) -> Analysis {
    let mut a = Analysis::default();
    analyze_into(command, 0, &mut a);
    a
}

fn analyze_into(command: &str, depth: usize, a: &mut Analysis) {
    for cmd in split_commands(command) {
        // クライアントの名前を、実行ではなく文字として扱うコマンド
        let head = cmd
            .words
            .first()
            .map(|w| w.text.rsplit('/').next().unwrap_or(""))
            .unwrap_or("");
        if TEXT_ONLY.contains(&head) {
            continue;
        }
        for (i, w) in cmd.words.iter().enumerate() {
            let base = w.text.rsplit('/').next().unwrap_or("");
            if let Some(client) = Client::from_name(base)
                && !w.expands
            {
                handle_client(client, &cmd.words[i + 1..], a);
                continue;
            }
            // `bash -c "psql ..."` や `ssh host "psql ..."` のように、引数の文字列の中にある呼び出し
            if (w.text.contains(char::is_whitespace) || w.expands) && mentions_db_client(&w.text) {
                if depth >= MAX_DEPTH {
                    a.problems.push(
                        "入れ子が深すぎて、データベースのクライアントの呼び出しを検査できない"
                            .into(),
                    );
                } else if w.expands && !w.text.contains(char::is_whitespace) {
                    a.problems.push(
                        "変数やコマンド置換の中のクライアントの呼び出しは検査できない".into(),
                    );
                } else {
                    analyze_into(&w.text, depth + 1, a);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Client {
    Psql,
    Mysql,
    PgDump,
    MysqlDump,
    Interactive,
}

impl Client {
    fn from_name(n: &str) -> Option<Client> {
        match n {
            "psql" => Some(Client::Psql),
            "mysql" | "mariadb" => Some(Client::Mysql),
            "pg_dump" | "pg_dumpall" => Some(Client::PgDump),
            "mysqldump" | "mariadb-dump" => Some(Client::MysqlDump),
            "pgcli" | "mycli" => Some(Client::Interactive),
            _ => None,
        }
    }
}

fn handle_client(client: Client, args: &[Word], a: &mut Analysis) {
    match client {
        Client::Psql => handle_psql(args, a),
        Client::Mysql => handle_mysql(args, a),
        Client::PgDump => {
            let schema_only = args.iter().any(|w| {
                matches!(
                    w.text.as_str(),
                    "-s" | "--schema-only" | "-g" | "--globals-only"
                )
            });
            if !schema_only {
                a.problems.push(
                    "pg_dump はデータを出力する。スキーマだけなら --schema-only を付ける".into(),
                );
            }
        }
        Client::MysqlDump => {
            let no_data = args
                .iter()
                .any(|w| matches!(w.text.as_str(), "-d" | "--no-data"));
            if !no_data {
                a.problems.push(
                    "mysqldump はデータを出力する。スキーマだけなら --no-data を付ける".into(),
                );
            }
        }
        Client::Interactive => a
            .problems
            .push("pgcli と mycli は、渡された SQL を取り出せないため、Claude が実行しない".into()),
    }
}

fn push_sql(d: Dialect, w: Option<&Word>, a: &mut Analysis) {
    match w {
        None => a.problems.push("SQL を渡すオプションに値がない".into()),
        Some(w) if w.expands => a.problems.push(
            "SQL に変数やコマンド置換が含まれる。展開後の SQL を検査できないため、SQL を文字列で直接書く"
                .into(),
        ),
        Some(w) => a.sqls.push((d, w.text.clone())),
    }
}

const NEEDS_STDIN: &str =
    "標準入力やファイルから SQL を渡す形は検査できない。-c (mysql は -e) で SQL を文字列として渡す";

fn handle_psql(args: &[Word], a: &mut Analysis) {
    // 値を取るオプション(c と f は別に扱う)
    const TAKES_ARG: &str = "dhpUoFLPRTv";
    let mut have_sql = false;
    let mut no_sql_needed = false;
    let mut i = 0;
    while i < args.len() {
        let t = args[i].text.as_str();
        i += 1;
        if let Some(long) = t.strip_prefix("--") {
            let (name, val) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            match name {
                "command" => {
                    have_sql = true;
                    let w = match val {
                        Some(v) => Some(Word {
                            text: v,
                            expands: args[i - 1].expands,
                        }),
                        None => {
                            let w = args.get(i).cloned();
                            i += 1;
                            w
                        }
                    };
                    handle_psql_sql(w.as_ref(), a);
                }
                "file" => {
                    have_sql = true;
                    a.problems.push(NEEDS_STDIN.into());
                    if val.is_none() {
                        i += 1;
                    }
                }
                "list" | "version" | "help" => no_sql_needed = true,
                _ => {}
            }
        } else if let Some(flags) = t.strip_prefix('-') {
            let chars: Vec<char> = flags.chars().collect();
            let mut k = 0;
            while k < chars.len() {
                let ch = chars[k];
                k += 1;
                if ch == 'c' || ch == 'f' || TAKES_ARG.contains(ch) {
                    let rest: String = chars[k..].iter().collect();
                    let w = if rest.is_empty() {
                        let w = args.get(i).cloned();
                        i += 1;
                        w
                    } else {
                        Some(Word {
                            text: rest,
                            expands: args[i - 1].expands,
                        })
                    };
                    if ch == 'c' {
                        have_sql = true;
                        handle_psql_sql(w.as_ref(), a);
                    } else if ch == 'f' {
                        have_sql = true;
                        a.problems.push(NEEDS_STDIN.into());
                    }
                    break;
                }
                if matches!(ch, 'l' | 'V' | '?') {
                    no_sql_needed = true;
                }
            }
        }
    }
    if !have_sql && !no_sql_needed {
        a.problems.push(NEEDS_STDIN.into());
    }
}

fn handle_psql_sql(w: Option<&Word>, a: &mut Analysis) {
    let Some(w) = w else {
        return push_sql(Dialect::Postgres, None, a);
    };
    let t = w.text.trim_start();
    if t.starts_with('\\') {
        // メタコマンドは、スキーマだけを返す読み取りのものに限る
        static META_OK: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\\(?:d[A-Za-z+]*|l\+?|conninfo|timing|x|\?)(?:\s|$)").unwrap()
        });
        if w.expands || !META_OK.is_match(t) {
            a.problems.push(
                "psql のメタコマンドは、\\d や \\l のようなスキーマの表示だけを許す(\\copy などは検査できない)"
                    .into(),
            );
        }
        return;
    }
    push_sql(Dialect::Postgres, Some(w), a);
}

fn handle_mysql(args: &[Word], a: &mut Analysis) {
    // 値を取らない短いオプション(-Bse のようにまとめて書かれる)
    const NO_ARG: &str = "BNsrtvVEiqCAGT";
    let mut have_sql = false;
    let mut no_sql_needed = false;
    let mut i = 0;
    while i < args.len() {
        let t = args[i].text.as_str();
        i += 1;
        if let Some(long) = t.strip_prefix("--") {
            let (name, val) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            match name {
                "execute" => {
                    have_sql = true;
                    let w = match val {
                        Some(v) => Some(Word {
                            text: v,
                            expands: args[i - 1].expands,
                        }),
                        None => {
                            let w = args.get(i).cloned();
                            i += 1;
                            w
                        }
                    };
                    push_sql(Dialect::MySql, w.as_ref(), a);
                }
                "version" | "help" => no_sql_needed = true,
                _ => {}
            }
        } else if let Some(flags) = t.strip_prefix('-') {
            if flags == "V" || flags == "?" {
                no_sql_needed = true;
            } else if let Some(rest) = flags.strip_prefix('e') {
                // -e "SQL" または -e"SQL"
                have_sql = true;
                let w = if rest.is_empty() {
                    let w = args.get(i).cloned();
                    i += 1;
                    w
                } else {
                    Some(Word {
                        text: rest.to_string(),
                        expands: args[i - 1].expands,
                    })
                };
                push_sql(Dialect::MySql, w.as_ref(), a);
            } else if flags.len() > 1
                && flags.ends_with('e')
                && flags[..flags.len() - 1].chars().all(|c| NO_ARG.contains(c))
            {
                // -Bse "SQL"
                have_sql = true;
                let w = args.get(i).cloned();
                i += 1;
                push_sql(Dialect::MySql, w.as_ref(), a);
            }
        }
    }
    if !have_sql && !no_sql_needed {
        a.problems.push(NEEDS_STDIN.into());
    }
}

/// 引用符、エスケープ、`|` `&` `;` `(` `)` 改行による区切りを解釈して、単純なコマンドに分ける。
#[allow(unused_assignments)]
pub fn split_commands(input: &str) -> Vec<Cmd> {
    let chars: Vec<char> = input.chars().collect();
    let mut cmds: Vec<Cmd> = Vec::new();
    let mut cur = Cmd::default();
    let mut buf = String::new();
    let mut in_word = false;
    let mut expands = false;
    let mut i = 0;

    macro_rules! end_word {
        () => {{
            if in_word {
                cur.words.push(Word {
                    text: std::mem::take(&mut buf),
                    expands,
                });
                in_word = false;
                expands = false;
            }
        }};
    }
    macro_rules! end_cmd {
        () => {{
            end_word!();
            if !cur.words.is_empty() {
                cmds.push(std::mem::take(&mut cur));
            }
        }};
    }

    while i < chars.len() {
        let c = chars[i];
        match c {
            '\'' => {
                in_word = true;
                i += 1;
                while i < chars.len() && chars[i] != '\'' {
                    buf.push(chars[i]);
                    i += 1;
                }
            }
            '"' => {
                in_word = true;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    if chars[i] == '\\' && i + 1 < chars.len() && "\"\\$`".contains(chars[i + 1]) {
                        i += 1;
                        buf.push(chars[i]);
                    } else {
                        if chars[i] == '$' || chars[i] == '`' {
                            expands = true;
                        }
                        buf.push(chars[i]);
                    }
                    i += 1;
                }
            }
            '\\' => {
                if i + 1 < chars.len() {
                    i += 1;
                    if chars[i] != '\n' {
                        in_word = true;
                        buf.push(chars[i]);
                    }
                }
            }
            '$' | '`' => {
                in_word = true;
                expands = true;
                buf.push(c);
            }
            '#' if !in_word => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            c if c.is_whitespace() && c != '\n' => end_word!(),
            '\n' | '|' | '&' | ';' | '(' | ')' => end_cmd!(),
            '<' | '>' => end_word!(),
            _ => {
                in_word = true;
                buf.push(c);
            }
        }
        i += 1;
    }
    end_cmd!();
    cmds
}
