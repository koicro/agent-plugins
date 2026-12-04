//! 値の形から個人情報と認証情報を見つける検出器。
//! 検査用の数字(Luhn、mod 97 など)で検証できるものだけを `strong` とし、
//! 誤検出が起きやすいものは `weak` にする。

use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: &'static str,
    pub start: usize,
    pub end: usize,
    /// true の検出だけを出力の伏せ字に使う
    pub strong: bool,
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}").unwrap()
});
static PHONE_INTL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\+\d{1,3}[ -]?\d{1,4}(?:[ -]?\d{2,4}){2,3}").unwrap());
static PHONE_JP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"0\d{1,4}-\d{1,4}-\d{3,4}").unwrap());
static MOBILE_BARE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"0[789]0\d{8}").unwrap());
/// 数字の列。空白かハイフン 1 つで区切られた数字のまとまりも 1 つの列とする
static DIGIT_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:[ -]\d+)*").unwrap());
static MY_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\d{4}[ -]?\d{4}[ -]?\d{4}").unwrap());
static IPV4: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:\d{1,3}\.){3}\d{1,3}").unwrap());
static IBAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Z]{2}\d{2}[A-Z0-9]{11,30}").unwrap());
static SECRETS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
        r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
        r"\bgh[pousr]_[A-Za-z0-9]{36,}",
        r"\bxox[abprs]-[A-Za-z0-9-]{10,}",
        r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        r"\bsk-[A-Za-z0-9_-]{20,}",
        r"\$2[abxy]\$\d{2}\$[./A-Za-z0-9]{53}",
        r"\$argon2(?:id|i|d)\$[^\s'\x22]+",
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});

/// 利用者が例として使ってよいと決まっているカード番号(決済事業者のテスト用)
const TEST_CARDS: &[&str] = &[
    "4111111111111111",
    "4242424242424242",
    "4012888888881881",
    "4000056655665556",
    "5555555555554444",
    "5105105105105100",
    "378282246309005",
    "371449635398431",
    "6011111111111117",
    "3530111333300000",
    "30569309025904",
];

/// 文字列のうち個人情報や認証情報の形をしている部分を、位置の順に返す。
/// 重なる検出は、先に見つかった strong のものを残す。
pub fn find(text: &str) -> Vec<Finding> {
    let mut found: Vec<Finding> = Vec::new();

    for m in EMAIL.find_iter(text) {
        if !is_reserved_email_domain(&m.as_str()[m.as_str().rfind('@').unwrap() + 1..]) {
            found.push(f("email", m.start(), m.end(), true));
        }
    }
    for re in SECRETS.iter() {
        for m in re.find_iter(text) {
            found.push(f("secret", m.start(), m.end(), true));
        }
    }
    for m in IBAN.find_iter(text) {
        if bounded(text, m.start(), m.end(), |c| c.is_ascii_alphanumeric()) && iban_ok(m.as_str()) {
            found.push(f("iban", m.start(), m.end(), true));
        }
    }
    for run in DIGIT_RUN.find_iter(text) {
        found.extend(cards_in_run(run.start(), run.as_str()));
    }
    for m in PHONE_INTL.find_iter(text).chain(PHONE_JP.find_iter(text)) {
        if !bounded(text, m.start(), m.end(), |c| c.is_ascii_digit()) {
            continue;
        }
        let digits: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
        let n = digits.len();
        let ok = if m.as_str().starts_with('+') {
            (9..=15).contains(&n)
        } else {
            n == 10 || n == 11
        };
        if ok && !digits.chars().all(|c| c == '0') {
            found.push(f("phone", m.start(), m.end(), true));
        }
    }
    for m in MOBILE_BARE.find_iter(text) {
        if bounded(text, m.start(), m.end(), |c| c.is_ascii_digit()) {
            found.push(f("phone", m.start(), m.end(), false));
        }
    }
    for m in MY_NUMBER.find_iter(text) {
        // 区切り付きの長い数字列(カード番号など)の一部は対象にしない
        if !bounded(text, m.start(), m.end(), |c| c.is_ascii_digit())
            || joined_to_digits(text, m.start(), m.end())
        {
            continue;
        }
        let digits: String = m.as_str().chars().filter(char::is_ascii_digit).collect();
        if my_number_ok(&digits) && !digits.chars().all(|c| c == digits.as_bytes()[0] as char) {
            found.push(f("my_number", m.start(), m.end(), false));
        }
    }
    for m in IPV4.find_iter(text) {
        if bounded(text, m.start(), m.end(), |c| c.is_ascii_digit() || c == '.')
            && is_public_ipv4(m.as_str())
        {
            found.push(f("ip_address", m.start(), m.end(), false));
        }
    }

    // 位置の順に並べ、重なりは strong を優先して先のものを残す
    found.sort_by(|a, b| a.start.cmp(&b.start).then(b.strong.cmp(&a.strong)));
    let mut out: Vec<Finding> = Vec::new();
    for x in found {
        match out.last() {
            Some(last) if x.start < last.end => {
                if x.strong && !last.strong && x.end >= last.end {
                    out.pop();
                    out.push(x);
                }
            }
            _ => out.push(x),
        }
    }
    out
}

/// strong な検出だけを `[REDACTED:種類]` に置き換える。置き換えた種類を重複なく返す。
pub fn redact(text: &str) -> (String, Vec<&'static str>) {
    let mut out = String::with_capacity(text.len());
    let mut kinds: Vec<&'static str> = Vec::new();
    let mut pos = 0;
    for x in find(text).into_iter().filter(|x| x.strong) {
        out.push_str(&text[pos..x.start]);
        out.push_str(&format!("[REDACTED:{}]", x.kind));
        pos = x.end;
        if !kinds.contains(&x.kind) {
            kinds.push(x.kind);
        }
    }
    out.push_str(&text[pos..]);
    (out, kinds)
}

fn f(kind: &'static str, start: usize, end: usize, strong: bool) -> Finding {
    Finding {
        kind,
        start,
        end,
        strong,
    }
}

/// 一致した範囲の前後が、禁止された文字でないことを確かめる(正規表現に先読みがないため)
fn bounded(text: &str, start: usize, end: usize, bad: impl Fn(char) -> bool) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(&bad) && !after.is_some_and(&bad)
}

/// 数字の列を区切りで分けたまとまりの、連続する範囲のうち、カード番号として成り立つものを返す。
/// 直前や直後に別の数字が連なっていても、その部分だけを取り出せるようにするため、範囲を総当たりする。
fn cards_in_run(offset: usize, run: &str) -> Vec<Finding> {
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in run.char_indices() {
        match (c.is_ascii_digit(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                groups.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        groups.push((s, run.len()));
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < groups.len() {
        let mut hit = None;
        let mut digits = String::new();
        for (j, g) in groups.iter().enumerate().skip(i) {
            digits.push_str(&run[g.0..g.1]);
            if digits.len() > 19 {
                break;
            }
            if (13..=19).contains(&digits.len())
                && matches!(digits.as_bytes()[0], b'3'..=b'6')
                && luhn_ok(&digits)
                && !TEST_CARDS.contains(&digits.as_str())
            {
                hit = Some(j); // 最も長い範囲を採る
            }
        }
        match hit {
            Some(j) => {
                out.push(f(
                    "credit_card",
                    offset + groups[i].0,
                    offset + groups[j].1,
                    true,
                ));
                i = j + 1;
            }
            None => i += 1,
        }
    }
    out
}

/// 前後が「区切り(空白かハイフン)と数字」で続いているか
fn joined_to_digits(text: &str, start: usize, end: usize) -> bool {
    let mut before = text[..start].chars().rev();
    let b = matches!(before.next(), Some(' ' | '-'))
        && before.next().is_some_and(|c| c.is_ascii_digit());
    let mut after = text[end..].chars();
    let a =
        matches!(after.next(), Some(' ' | '-')) && after.next().is_some_and(|c| c.is_ascii_digit());
    a || b
}

fn is_reserved_email_domain(domain: &str) -> bool {
    let d = domain.to_ascii_lowercase();
    matches!(
        d.as_str(),
        "example.com" | "example.org" | "example.net" | "localhost"
    ) || d.ends_with(".example.com")
        || d.ends_with(".example.org")
        || d.ends_with(".example.net")
        || d.ends_with(".example")
        || d.ends_with(".test")
        || d.ends_with(".invalid")
        || d.ends_with(".localhost")
}

pub fn luhn_ok(digits: &str) -> bool {
    let mut sum = 0;
    for (i, c) in digits.chars().rev().enumerate() {
        let mut d = c.to_digit(10).unwrap();
        if i % 2 == 1 {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
    }
    sum % 10 == 0
}

/// マイナンバー(個人番号)の検査用数字
pub fn my_number_ok(digits: &str) -> bool {
    if digits.len() != 12 {
        return false;
    }
    let d: Vec<u32> = digits.chars().map(|c| c.to_digit(10).unwrap()).collect();
    let mut sum = 0;
    for n in 1..=11u32 {
        let p = d[(11 - n) as usize];
        let q = if n <= 6 { n + 1 } else { n - 5 };
        sum += p * q;
    }
    let r = sum % 11;
    let check = if r <= 1 { 0 } else { 11 - r };
    check == d[11]
}

pub fn iban_ok(s: &str) -> bool {
    if !(15..=34).contains(&s.len()) {
        return false;
    }
    let rearranged: String = s[4..].chars().chain(s[..4].chars()).collect();
    let mut rem: u32 = 0;
    for c in rearranged.chars() {
        let v = if c.is_ascii_digit() {
            c.to_digit(10).unwrap()
        } else {
            c as u32 - 'A' as u32 + 10
        };
        rem = if v >= 10 {
            (rem * 100 + v) % 97
        } else {
            (rem * 10 + v) % 97
        };
    }
    rem == 1
}

fn is_public_ipv4(s: &str) -> bool {
    let parts: Vec<u32> = s.split('.').filter_map(|p| p.parse().ok()).collect();
    if parts.len() != 4 || parts.iter().any(|&p| p > 255) {
        return false;
    }
    let (a, b, c) = (parts[0], parts[1], parts[2]);
    !(a == 0
        || a == 10
        || a == 127
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 169 && b == 254)
        || (a == 192 && b == 0 && c == 2)
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224)
}
