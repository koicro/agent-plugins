use pii_guard::config::Config;

#[test]
fn counts_pii_columns() {
    let _ = Config::default().pii_column_count();
}
