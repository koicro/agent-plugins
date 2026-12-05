use test_gate::lcov::parse;

#[test]
fn reads_hits_of_each_line_by_file() {
    let text = "TN:\nSF:/w/p/src/a.rs\nFN:1,f\nDA:1,3\nDA:2,0\nend_of_record\nSF:src/b.py\nDA:5,1\nend_of_record\n";
    let lcov = parse(text);
    assert_eq!(lcov["/w/p/src/a.rs"][&1], 3);
    assert_eq!(lcov["/w/p/src/a.rs"][&2], 0);
    assert_eq!(lcov["src/b.py"][&5], 1);
    assert_eq!(lcov.len(), 2);
}

#[test]
fn hits_of_the_same_line_are_added_up() {
    let text = "SF:a.rs\nDA:1,0\nDA:1,2\nend_of_record\nSF:a.rs\nDA:1,1\nend_of_record\n";
    assert_eq!(parse(text)["a.rs"][&1], 3);
}

#[test]
fn checksum_after_hits_is_ignored() {
    assert_eq!(
        parse("SF:a.rs\nDA:4,2,abcdef\nend_of_record\n")["a.rs"][&4],
        2
    );
}
