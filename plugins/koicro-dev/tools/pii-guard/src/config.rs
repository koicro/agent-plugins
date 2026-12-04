//! 個人情報の列名の判定と、プロジェクトごとの設定(`.claude/pii-guard.json`)

use std::collections::HashSet;
use std::path::Path;

const DEFAULT_EXACT: &[&str] = &[
    "name",
    "handle",
    "first_name",
    "last_name",
    "full_name",
    "family_name",
    "given_name",
    "kana",
    "tel",
    "phone",
    "mobile",
    "email",
    "mail",
    "address",
    "zip",
    "zipcode",
    "postal_code",
    "birthday",
    "birthdate",
    "birth_date",
    "dob",
    "ssn",
    "password",
    "passwd",
    "pwd",
    "token",
    "secret",
    "ip",
    "ip_address",
    "memo",
    "note",
    "notes",
    "remarks",
    "comment",
    "comments",
    "message",
    "body",
    "content",
    "bio",
];

const DEFAULT_SUBSTRINGS: &[&str] = &[
    "email",
    "e_mail",
    "phone",
    "mobile",
    "birth",
    "address",
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "credit",
    "card_number",
    "cardnumber",
    "my_number",
    "mynumber",
    "ssn",
    "kana",
    "first_name",
    "last_name",
    "full_name",
    "family_name",
    "given_name",
    "firstname",
    "lastname",
    "fullname",
    "ip_addr",
];

#[derive(Debug, Clone)]
pub struct Config {
    exact: HashSet<String>,
    substrings: Vec<String>,
    allow: HashSet<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            exact: DEFAULT_EXACT.iter().map(|s| s.to_string()).collect(),
            substrings: DEFAULT_SUBSTRINGS.iter().map(|s| s.to_string()).collect(),
            allow: HashSet::new(),
        }
    }
}

impl Config {
    /// `<dir>/.claude/pii-guard.json` があれば読む。無ければ既定の設定を返す。
    /// 読めない、または形が正しくない場合は、見逃しを避けるためエラーにする。
    pub fn load(dir: &Path) -> Result<Config, String> {
        let path = dir.join(".claude").join("pii-guard.json");
        if !path.exists() {
            return Ok(Config::default());
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("{} を読めない ({e})", path.display()))?;
        Config::from_json(&text).map_err(|e| format!("{} が正しくない ({e})", path.display()))
    }

    pub fn from_json(text: &str) -> Result<Config, String> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let obj = v.as_object().ok_or("トップレベルがオブジェクトではない")?;
        let mut cfg = Config::default();
        for (key, val) in obj {
            let list = || -> Result<Vec<String>, String> {
                val.as_array()
                    .ok_or(format!("{key} が配列ではない"))?
                    .iter()
                    .map(|x| {
                        x.as_str()
                            .map(|s| s.to_ascii_lowercase())
                            .ok_or(format!("{key} に文字列でない値がある"))
                    })
                    .collect()
            };
            match key.as_str() {
                "pii_columns" => cfg.exact.extend(list()?),
                "pii_column_substrings" => cfg.substrings.extend(list()?),
                "allow_columns" => cfg.allow.extend(list()?),
                other => return Err(format!("未知のキー {other}")),
            }
        }
        Ok(cfg)
    }

    pub fn is_pii(&self, column: &str) -> bool {
        let c = column.to_ascii_lowercase();
        if c.len() > 1000 {
            return false;
        }
        if self.allow.contains(&c) {
            return false;
        }
        self.exact.contains(&c) || self.substrings.iter().any(|s| c.contains(s.as_str()))
    }
}
