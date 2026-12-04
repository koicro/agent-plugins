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
    /// ヒアドキュメントの本文と、区切りの語が引用符で囲まれていたか(本文の展開がないか)
    pub heredocs: Vec<(String, bool)>,
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub sqls: Vec<(Dialect, String)>,
    pub problems: Vec<String>,
    /// データベースのクライアントを実際に呼んでいるコマンドがある
    pub invoked: bool,
    /// 呼び出しが、PATH の先頭に置いた代替の実行ファイル(shim)を通らない。
    /// 絶対パス、sudo、ssh、コンテナの中の呼び出しなどが該当する
    pub needs_wrap: bool,
}

const MAX_DEPTH: usize = 3;

/// 実行する先の PATH を変える、または別のマシンやコンテナで実行するコマンド
const RESETS_PATH: &[&str] = &["sudo", "doas", "su", "runuser", "chroot", "nsenter"];

/// クライアントの名前を実行せず、文字として扱うコマンド
const IGNORED: &[&str] = &[
    "echo",
    "printf",
    "grep",
    "egrep",
    "fgrep",
    "rg",
    "cat",
    "which",
    "whereis",
    "type",
    "man",
    "ls",
    "head",
    "tail",
    "wc",
    "diff",
    "less",
    "more",
    "systemctl",
    "service",
    "journalctl",
    "brew",
    "apt",
    "apt-get",
    "dnf",
    "yum",
    "pip",
    "pip3",
    "npm",
    "pnpm",
    "yarn",
    "cp",
    "mv",
    "rm",
    "touch",
    "mkdir",
    "chown",
    "chgrp",
    "chmod",
    "id",
    "getent",
    "useradd",
    "usermod",
    "userdel",
    "groupadd",
    "ps",
    "pgrep",
    "pkill",
    "kill",
    "tar",
    "unzip",
    "curl",
    "wget",
    "open",
    "code",
    "vim",
    "nano",
];
/// 引数のどこかにクライアントの呼び出しを持ちうるコマンド
const SCANNERS: &[&str] = &["find", "ssh", "eval", "su", "runuser", "parallel"];
/// sudo と doas で、次の語がユーザー名などの値になるオプション
const SUDO_VALUE_OPTIONS: &[&str] = &[
    "-u", "-g", "-h", "-p", "-C", "-D", "-R", "-T", "-U", "-r", "-t",
];
const CONTAINER_TOOLS: &[&str] = &[
    "docker",
    "podman",
    "nerdctl",
    "kubectl",
    "oc",
    "docker-compose",
    "compose",
];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "ash"];
/// 文字列として渡されたスクリプトを実行できるコマンド。中のクライアントの呼び出しは検査できない
const INTERPRETERS: &[&str] = &[
    "awk", "gawk", "sed", "perl", "python", "python3", "ruby", "node", "php", "lua",
];

fn base_name(w: &Word) -> &str {
    w.text.rsplit('/').next().unwrap_or("")
}

fn is_assignment(w: &Word) -> bool {
    match w.text.split_once('=') {
        Some((name, _)) => {
            !name.is_empty()
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

fn is_nested_script(w: &Word) -> bool {
    (w.text.contains(char::is_whitespace) || w.expands) && mentions_db_client(&w.text)
}

pub fn analyze(command: &str) -> Analysis {
    let mut a = Analysis::default();
    analyze_into(command, 0, &mut a);
    a
}

fn analyze_into(command: &str, depth: usize, a: &mut Analysis) {
    for cmd in split_commands(command) {
        let words: Vec<&Word> = cmd.words.iter().skip_while(|w| is_assignment(w)).collect();
        // 標準入力の内容をコマンドとして実行するコマンド
        let mut runs_stdin = false;
        let mut path_changed = false;
        // sudo や doas の -u の値(ユーザー名)は、コマンドではない
        let mut wrapper = false;
        let mut skip_value = false;
        // 最初に見分けられるコマンドの語を探す。sudo や env のような中継のコマンドと、
        // そのオプションは、見分けられない語として読み飛ばす
        for (i, w) in words.iter().enumerate() {
            if w.expands && !w.text.contains(char::is_whitespace) && mentions_db_client(&w.text) {
                a.problems
                    .push("変数やコマンド置換の中のクライアントの呼び出しは検査できない".into());
                continue;
            }
            if w.expands {
                continue;
            }
            if skip_value {
                skip_value = false;
                continue;
            }
            if wrapper && SUDO_VALUE_OPTIONS.contains(&w.text.as_str()) {
                skip_value = true;
                continue;
            }
            let base = base_name(w);
            let rest = &words[i + 1..];
            if let Some(client) = Client::from_name(base) {
                a.invoked = true;
                a.needs_wrap |= path_changed || w.text.contains('/');
                handle_client(client, rest, a);
                break;
            }
            if RESETS_PATH.contains(&base) {
                path_changed = true;
                wrapper |= matches!(base, "sudo" | "doas");
            }
            if IGNORED.contains(&base) {
                break;
            }
            if base == "git" {
                // git は、-c や別名で任意のコマンドを実行できる
                let risky = rest
                    .iter()
                    .any(|x| x.text == "-c" || x.text.starts_with('!'));
                if risky && rest.iter().any(|x| mentions_db_client(&x.text)) {
                    a.problems
                        .push("git の別名などの中のクライアントの呼び出しは検査できない".into());
                }
                break;
            }
            if INTERPRETERS.contains(&base) {
                if rest.iter().any(|x| mentions_db_client(&x.text)) {
                    a.problems.push(format!(
                        "{base} の中のクライアントの呼び出しは検査できない。クライアントを直接呼ぶ"
                    ));
                }
                break;
            }
            let container = CONTAINER_TOOLS.contains(&base);
            let runs_command = container
                && rest
                    .iter()
                    .any(|x| matches!(x.text.as_str(), "exec" | "run" | "--"));
            if SHELLS.contains(&base) || SCANNERS.contains(&base) || runs_command {
                runs_stdin = true;
                // ssh とコンテナの中の呼び出しは、この PATH の shim を通らない
                path_changed |= container || matches!(base, "ssh" | "su");
                if matches!(base, "su" | "runuser") {
                    let rest = without_user(rest);
                    scan_rest(&rest, container, path_changed, depth, a);
                } else {
                    scan_rest(rest, container, path_changed, depth, a);
                }
                break;
            }
            if container {
                break;
            }
        }
        for (body, quoted) in &cmd.heredocs {
            if !mentions_db_client(body) {
                continue;
            }
            // シェルや ssh に渡す本文は、コマンドとして実行される。
            // 引用符のない区切りの本文は、$(...) や `...` が実行される
            let executed = runs_stdin || (!quoted && (body.contains("$(") || body.contains('`')));
            if !executed {
                continue;
            }
            if depth >= MAX_DEPTH {
                a.problems.push(
                    "入れ子が深すぎて、データベースのクライアントの呼び出しを検査できない".into(),
                );
            } else {
                analyze_into(body, depth + 1, a);
            }
        }
    }
}

/// su と runuser の引数から、ユーザー名やグループ名を除く。-c の値(実行するコマンド)は残す。
/// `--` の後は、実行するコマンドである
fn without_user<'a>(rest: &[&'a Word]) -> Vec<&'a Word> {
    let mut out = Vec::new();
    let mut by_option = false;
    let mut positional_seen = false;
    let mut i = 0;
    while i < rest.len() {
        let w = rest[i];
        let t = w.text.as_str();
        if t == "--" {
            out.extend_from_slice(&rest[i + 1..]);
            break;
        }
        if matches!(t, "-u" | "-l" | "-g" | "-G" | "-s" | "-w") {
            by_option |= matches!(t, "-u" | "-l");
            i += 2;
            continue;
        }
        if t == "-c" {
            if let Some(v) = rest.get(i + 1) {
                out.push(*v);
            }
            i += 2;
            continue;
        }
        if !t.starts_with('-') && !positional_seen && !by_option {
            // su [オプション] [ユーザー名]
            positional_seen = true;
            i += 1;
            continue;
        }
        if !t.starts_with('-') {
            out.push(w);
        }
        i += 1;
    }
    out
}

/// 引数のどこかにあるクライアントの呼び出しと、引数の文字列に入れ子になった呼び出しを探す
fn scan_rest(rest: &[&Word], container: bool, path_changed: bool, depth: usize, a: &mut Analysis) {
    for (j, x) in rest.iter().enumerate() {
        if !x.expands
            && let Some(client) = Client::from_name(base_name(x))
        {
            // `docker run -d --name db mysql` の mysql は、イメージの名前であり、呼び出しではない
            if container && j + 1 == rest.len() {
                continue;
            }
            a.invoked = true;
            a.needs_wrap |= path_changed || x.text.contains('/');
            handle_client(client, &rest[j + 1..], a);
            return;
        }
        if is_nested_script(x) {
            if depth >= MAX_DEPTH {
                a.problems.push(
                    "入れ子が深すぎて、データベースのクライアントの呼び出しを検査できない".into(),
                );
            } else if x.expands && !x.text.contains(char::is_whitespace) {
                a.problems
                    .push("変数やコマンド置換の中のクライアントの呼び出しは検査できない".into());
            } else {
                analyze_into(&x.text, depth + 1, a);
                // ssh やコンテナの中の文字列に書かれた呼び出しも、shim を通らない
                a.needs_wrap |= path_changed && a.invoked;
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

fn handle_client(client: Client, args: &[&Word], a: &mut Analysis) {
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

fn handle_psql(args: &[&Word], a: &mut Analysis) {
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
                            let w = args.get(i).map(|w| (*w).clone());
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
                        let w = args.get(i).map(|w| (*w).clone());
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

fn handle_mysql(args: &[&Word], a: &mut Analysis) {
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
                            let w = args.get(i).map(|w| (*w).clone());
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
                    let w = args.get(i).map(|w| (*w).clone());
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
                let w = args.get(i).map(|w| (*w).clone());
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
    // 本文を読み込む前のヒアドキュメント (区切りの語、先頭のタブを除くか、引用符付きか、持ち主のコマンドの位置)
    let mut pending: Vec<(String, bool, bool, usize)> = Vec::new();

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
            '\n' => {
                end_cmd!();
                for (delim, strip, quoted, owner) in std::mem::take(&mut pending) {
                    let mut body = String::new();
                    let mut j = i + 1;
                    while j < chars.len() {
                        let end = chars[j..]
                            .iter()
                            .position(|&c| c == '\n')
                            .map_or(chars.len(), |p| j + p);
                        let line: String = chars[j..end].iter().collect();
                        j = (end + 1).min(chars.len() + 1);
                        let cmp = if strip {
                            line.trim_start_matches('\t')
                        } else {
                            line.as_str()
                        };
                        if cmp == delim {
                            break;
                        }
                        body.push_str(&line);
                        body.push('\n');
                    }
                    if let Some(c) = cmds.get_mut(owner) {
                        c.heredocs.push((body, quoted));
                    }
                    i = j.saturating_sub(1).min(chars.len());
                }
            }
            '|' | '&' | ';' | '(' | ')' => end_cmd!(),
            '<' if chars.get(i + 1) == Some(&'<') && chars.get(i + 2) != Some(&'<') => {
                end_word!();
                let mut j = i + 2;
                let strip = chars.get(j) == Some(&'-');
                if strip {
                    j += 1;
                }
                while chars.get(j).is_some_and(|c| *c == ' ' || *c == '\t') {
                    j += 1;
                }
                let mut delim = String::new();
                let mut quoted = false;
                while let Some(&c) = chars.get(j) {
                    if c == '\'' || c == '"' {
                        quoted = true;
                        j += 1;
                        while chars.get(j).is_some_and(|x| *x != c) {
                            delim.push(chars[j]);
                            j += 1;
                        }
                        j += 1;
                    } else if c == '\\' {
                        quoted = true;
                        j += 1;
                    } else if c.is_whitespace() || "|&;()<>".contains(c) {
                        break;
                    } else {
                        delim.push(c);
                        j += 1;
                    }
                }
                pending.push((delim, strip, quoted, cmds.len()));
                i = j;
                continue;
            }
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
