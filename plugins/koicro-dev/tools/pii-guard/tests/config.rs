use pii_guard::config::Config;

#[test]
fn handle_is_pii() {
    assert!(Config::default().is_pii("handle"));
}
