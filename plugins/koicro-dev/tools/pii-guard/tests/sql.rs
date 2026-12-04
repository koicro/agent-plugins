use pii_guard::config::Config;
use pii_guard::sql::{Dialect::*, check};

fn bad(sql: &str, d: pii_guard::sql::Dialect) -> bool {
    !check(sql, d, &Config::default()).is_empty()
}

#[test]
fn allowed_queries() {
    let ok = [
        "SELECT COUNT(*) FROM users",
        "SELECT COUNT(DISTINCT email) FROM users",
        "SELECT status, COUNT(*) FROM users GROUP BY status",
        "SELECT id, status FROM orders WHERE user_id = 42 LIMIT 10",
        "SELECT id FROM users WHERE email IS NOT NULL LIMIT 5",
        "SELECT id, LENGTH(email) AS n FROM users LIMIT 5",
        "SELECT id, email IS NULL AS no_email FROM users LIMIT 5",
        "SELECT id, email LIKE '%@corp%' AS corp FROM users LIMIT 5",
        "SELECT COUNT(*) FROM a JOIN b ON a.email = b.email",
        "SELECT id FROM orders WHERE EXISTS (SELECT * FROM users u WHERE u.id = orders.user_id) LIMIT 5",
        "SELECT id FROM orders WHERE user_id IN (SELECT id FROM users WHERE email IS NOT NULL) LIMIT 5",
        "SELECT 1",
        "SHOW TABLES",
        "SELECT id FROM users ORDER BY email LIMIT 3",
    ];
    for s in ok {
        assert!(!bad(s, MySql), "mysql {s}");
    }
    for s in &ok[..6] {
        assert!(!bad(s, Postgres), "pg {s}");
    }
    assert!(!bad("EXPLAIN SELECT id FROM users LIMIT 1", Postgres));
    assert!(!bad("SET search_path = public", Postgres));
}

#[test]
fn wildcards_are_denied() {
    for s in [
        "SELECT * FROM users LIMIT 1",
        "SELECT u.* FROM users u LIMIT 1",
        "SELECT COUNT(*) FROM (SELECT * FROM users) t",
        "WITH t AS (SELECT * FROM users) SELECT COUNT(*) FROM t",
        "SELECT id FROM a UNION SELECT * FROM users LIMIT 5",
    ] {
        assert!(bad(s, Postgres), "{s}");
    }
}

#[test]
fn pii_columns_in_the_output_are_denied() {
    for s in [
        "SELECT email FROM users LIMIT 1",
        "SELECT u.email FROM users u LIMIT 1",
        "SELECT email AS x FROM users LIMIT 1",
        "SELECT LOWER(email) FROM users LIMIT 1",
        "SELECT COALESCE(phone, '') FROM users LIMIT 1",
        "SELECT CASE WHEN id > 1 THEN email ELSE 'x' END FROM users LIMIT 1",
        "SELECT MAX(email) FROM users",
        "SELECT CONCAT(first_name, last_name) FROM users LIMIT 1",
        "SELECT CAST(birth_date AS CHAR) FROM users LIMIT 1",
        "SELECT t.x FROM (SELECT email AS x FROM users) t LIMIT 1",
        "SELECT (SELECT email FROM users LIMIT 1)",
        "SELECT id, address FROM users LIMIT 1",
        "SELECT user_email FROM logins LIMIT 1",
        "SELECT `email` FROM users LIMIT 1",
        "INSERT INTO t (a) VALUES (1) RETURNING email",
        "UPDATE users SET status = 1 WHERE id = 1 RETURNING *",
        "DELETE FROM users WHERE id = 1 RETURNING email",
    ] {
        let pg = bad(s, Postgres);
        let my = bad(s, MySql);
        assert!(pg || my, "{s}");
    }
    assert!(bad("SELECT \"email\" FROM users LIMIT 1", Postgres));
    assert!(bad("SELECT `email` FROM users LIMIT 1", MySql));
}

#[test]
fn rows_without_limit_are_denied_but_aggregates_are_not() {
    assert!(bad("SELECT id FROM orders", Postgres));
    assert!(bad("SELECT id FROM orders WHERE x = 1", MySql));
    assert!(!bad("SELECT id FROM orders LIMIT 3", MySql));
    assert!(!bad(
        "SELECT id FROM orders FETCH FIRST 3 ROWS ONLY",
        Postgres
    ));
    assert!(!bad("SELECT COUNT(*), MAX(id) FROM orders", Postgres));
    assert!(!bad("SELECT status FROM orders GROUP BY status", Postgres));
}

#[test]
fn unsupported_or_unparsable_statements_are_denied() {
    for s in [
        "COPY users TO STDOUT",
        "SELEC id FROM users",
        "DROP TABLE users",
        "SELECT id FROM users INTO OUTFILE '/tmp/x'",
        "",
    ] {
        let r1 = check(s, Postgres, &Config::default());
        let r2 = check(s, MySql, &Config::default());
        // 空の文字列は文がないため通る。それ以外はどちらかの方言で止まる
        if s.is_empty() {
            assert!(r1.is_empty());
        } else {
            assert!(!r1.is_empty() || !r2.is_empty(), "{s}");
        }
    }
    assert!(bad("COPY users TO STDOUT", Postgres));
    assert!(bad("DROP TABLE users", Postgres));
    assert!(bad("SELEC id FROM users", MySql));
}

#[test]
fn dialect_differences() {
    // MySQL では二重引用符は文字列、PostgreSQL では識別子
    assert!(!bad(
        "SELECT id FROM users WHERE name = \"x\" LIMIT 1",
        MySql
    ));
    assert!(bad("SELECT \"name\" FROM users LIMIT 1", Postgres));
    // バッククォートは MySQL の識別子で、PostgreSQL では構文エラー
    assert!(bad("SELECT `id` FROM users LIMIT 1", Postgres));
    assert!(!bad("SELECT `id` FROM users LIMIT 1", MySql));
    // PostgreSQL のドル引用符
    assert!(!bad(
        "SELECT id FROM users WHERE note = $$a'b$$ LIMIT 1",
        Postgres
    ));
}

#[test]
fn config_can_extend_and_allow() {
    let cfg = Config::from_json(
        r#"{"pii_columns":["nickname"],"pii_column_substrings":["secret_q"],"allow_columns":["name"]}"#,
    )
    .unwrap();
    assert!(!check("SELECT nickname FROM u LIMIT 1", Postgres, &cfg).is_empty());
    assert!(!check("SELECT secret_question FROM u LIMIT 1", Postgres, &cfg).is_empty());
    assert!(check("SELECT name FROM roles LIMIT 1", Postgres, &cfg).is_empty());
    assert!(Config::from_json("[]").is_err());
    assert!(Config::from_json(r#"{"unknown":[]}"#).is_err());
    assert!(Config::from_json(r#"{"pii_columns":"x"}"#).is_err());
}
