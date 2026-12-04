use pii_guard::detect::{find, iban_ok, luhn_ok, my_number_ok, redact};

fn kinds(text: &str) -> Vec<(&'static str, bool)> {
    find(text).into_iter().map(|f| (f.kind, f.strong)).collect()
}

/// 先頭の数字列に、Luhn が成り立つ最後の 1 桁を足す
fn with_luhn(prefix: &str) -> String {
    (0..10)
        .map(|d| format!("{prefix}{d}"))
        .find(|s| luhn_ok(s))
        .unwrap()
}

/// 11 桁に、マイナンバーの検査用数字を足す
fn with_my_number_check(first11: &str) -> String {
    (0..10)
        .map(|d| format!("{first11}{d}"))
        .find(|s| my_number_ok(s))
        .unwrap()
}

#[test]
fn email_is_detected_and_reserved_domains_are_not() {
    assert_eq!(kinds("contact taro@corp.co.jp now"), [("email", true)]);
    assert_eq!(kinds("a.b+c@sub.domain.io"), [("email", true)]);
    for ok in [
        "a@example.com",
        "a@mail.example.org",
        "a@x.test",
        "a@x.invalid",
        "a@localhost",
    ] {
        assert_eq!(kinds(ok), [], "{ok}");
    }
    assert_eq!(kinds("no at sign here, a@b"), []);
}

#[test]
fn phone_numbers() {
    for p in [
        "03-1234-5678",
        "090-1234-5678",
        "0120-123-456",
        "+81 90 1234 5678",
        "+1-415-555-0132",
    ] {
        assert_eq!(kinds(p), [("phone", true)], "{p}");
    }
    // 仮の値、日付、桁が合わないものは検出しない
    for p in [
        "000-0000-0000",
        "2024-01-15",
        "01-02-2024",
        "12-34",
        "1234567890123",
    ] {
        assert!(kinds(p).iter().all(|k| k.0 != "phone"), "{p}");
    }
    // 区切りのない携帯電話は weak
    assert_eq!(kinds("09012345678"), [("phone", false)]);
    // 長い数字列の一部は検出しない
    assert_eq!(kinds("109012345678"), []);
}

#[test]
fn credit_card_requires_luhn_prefix_and_is_not_a_test_number() {
    let card = with_luhn("453201511283036");
    assert_eq!(card.len(), 16);
    assert_eq!(kinds(&card), [("credit_card", true)]);
    let spaced = format!(
        "{} {} {} {}",
        &card[0..4],
        &card[4..8],
        &card[8..12],
        &card[12..16]
    );
    assert_eq!(kinds(&spaced), [("credit_card", true)]);
    // Luhn が成り立たない
    let bad = format!("{}{}", &card[..15], (card.as_bytes()[15] - b'0' + 1) % 10);
    assert_eq!(kinds(&bad), []);
    // 決済事業者のテスト用の番号は例として使ってよい
    assert_eq!(kinds("4111 1111 1111 1111"), []);
    assert_eq!(kinds("4242424242424242"), []);
    // 20 桁以上の数字列の一部は検出しない
    assert_eq!(kinds(&format!("{card}1234")), []);
}

#[test]
fn credit_card_next_to_other_numbers() {
    let card = with_luhn("453201511283036");
    for text in [
        format!("1 {card}"),
        format!("order 77 {card}"),
        format!("{card} 99"),
        format!("2024-01-15 {card}"),
        format!(
            "12 {} {} {} {}",
            &card[0..4],
            &card[4..8],
            &card[8..12],
            &card[12..16]
        ),
    ] {
        let k = kinds(&text);
        assert!(k.contains(&("credit_card", true)), "{text} -> {k:?}");
    }
    // 取り出した範囲は、カード番号の部分だけ
    let (t, _) = redact(&format!("order 77 {card} end"));
    assert_eq!(t, "order 77 [REDACTED:credit_card] end");
}

#[test]
fn my_number_is_weak_and_checked() {
    let n = with_my_number_check("12345678901");
    assert_eq!(kinds(&n), [("my_number", false)]);
    let spaced = format!("{} {} {}", &n[0..4], &n[4..8], &n[8..12]);
    assert_eq!(kinds(&spaced), [("my_number", false)]);
    let wrong = format!("{}{}", &n[..11], (n.as_bytes()[11] - b'0' + 1) % 10);
    assert_eq!(kinds(&wrong), []);
    assert_eq!(kinds("000000000000"), []);
}

#[test]
fn iban() {
    assert!(iban_ok("GB82WEST12345698765432"));
    assert!(!iban_ok("GB83WEST12345698765432"));
    assert_eq!(kinds("GB82WEST12345698765432"), [("iban", true)]);
    assert_eq!(kinds("GB83WEST12345698765432"), []);
}

#[test]
fn ipv4_public_only_and_weak() {
    assert_eq!(kinds("from 8.8.4.4 ok"), [("ip_address", false)]);
    for ip in [
        "10.0.0.1",
        "192.168.1.5",
        "127.0.0.1",
        "172.16.0.9",
        "203.0.113.7",
        "999.1.1.1",
        "1.2.3",
    ] {
        assert_eq!(kinds(ip), [], "{ip}");
    }
    assert_eq!(kinds("1.2.3.4.5"), []);
}

#[test]
fn secrets() {
    let samples = [
        "-----BEGIN RSA PRIVATE KEY-----",
        "AKIAABCDEFGHIJKLMNOP",
        &format!("ghp_{}", "a".repeat(36)),
        "xoxb-1234567890-abcdef",
        "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abcdefghijk",
        &format!("sk-{}", "A".repeat(24)),
        &format!("$2b$12${}", "a".repeat(53)),
        "$argon2id$v=19$m=65536,t=3,p=4$c29tZXNhbHQ$aGFzaA",
    ];
    for s in samples {
        assert_eq!(kinds(s), [("secret", true)], "{s}");
    }
}

#[test]
fn redact_replaces_only_strong_findings() {
    let (t, k) = redact("a@corp.co.jp / 03-1234-5678 / 09012345678 / 8.8.4.4");
    assert_eq!(
        t,
        "[REDACTED:email] / [REDACTED:phone] / 09012345678 / 8.8.4.4"
    );
    assert_eq!(k, ["email", "phone"]);
    let (t, k) = redact("nothing here");
    assert_eq!(t, "nothing here");
    assert!(k.is_empty());
}

#[test]
fn multibyte_text_around_a_value_is_kept() {
    let (t, _) = redact("連絡先は taro@corp.co.jp です");
    assert_eq!(t, "連絡先は [REDACTED:email] です");
}
