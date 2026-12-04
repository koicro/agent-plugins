use pii_guard::config::Config;

#[test]
fn counts_pii_columns() {
    let added = Config::from_json(r#"{"pii_columns": ["nickname"]}"#).unwrap();
    assert_eq!(
        added.pii_column_count(),
        Config::default().pii_column_count() + 1
    );
}
