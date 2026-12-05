//! Bash のコマンドから `git push` を探す。
//!
//! シェルの文法をすべては解釈しない。コマンドを `;`、`&`、`|`、改行で区切り、それぞれの先頭が `git`
//! (環境変数の代入と `env`、`command` などを除いた後)で、git の大域のオプションの次が `push` のものを探す。
//! 別名や、内部で push する別のコマンドは見つけられない。

use std::path::PathBuf;

/// コマンドに含まれる `git push` の、`-C` で指定したディレクトリ(なければ空のパス)。
pub fn pushes(command: &str) -> Vec<PathBuf> {
    segments(command)
        .iter()
        .filter_map(|words| push_dir(words))
        .collect()
}

/// コマンドを区切り、それぞれを語に分ける。引用符(' と ")の中の空白や区切りは語の一部とする。
fn segments(command: &str) -> Vec<Vec<String>> {
    let mut segments = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            } else if c == '\\' && q == '"' {
                if let Some(n) = chars.next() {
                    word.push(n);
                }
            } else {
                word.push(c);
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                in_word = true;
            }
            '\\' => {
                if let Some(n) = chars.next() {
                    word.push(n);
                    in_word = true;
                }
            }
            ';' | '&' | '|' | '\n' => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
                if !words.is_empty() {
                    segments.push(std::mem::take(&mut words));
                }
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            c => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    if !words.is_empty() {
        segments.push(words);
    }
    segments
}

/// 語の並びが `git push` なら、`-C` で指定したディレクトリ。
fn push_dir(words: &[String]) -> Option<PathBuf> {
    let mut rest = words.iter().map(String::as_str).skip_while(|w| {
        matches!(*w, "env" | "command" | "exec" | "nohup" | "time")
            || (w.contains('=') && !w.starts_with('-'))
    });
    let program = rest.next()?;
    if program.rsplit('/').next() != Some("git") {
        return None;
    }
    let mut dir = PathBuf::new();
    while let Some(w) = rest.next() {
        match w {
            "-C" => dir.push(rest.next()?),
            // 値を次の語にとる大域のオプション
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--exec-path" | "--config-env"
            | "--super-prefix" => {
                rest.next()?;
            }
            w if w.starts_with('-') => {}
            "push" => return Some(dir),
            _ => return None,
        }
    }
    None
}
