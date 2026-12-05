use std::path::PathBuf;

use test_gate::push::pushes;

fn dirs(d: &[&str]) -> Vec<PathBuf> {
    d.iter().map(PathBuf::from).collect()
}

#[test]
fn plain_push_is_found() {
    assert_eq!(pushes("git push"), dirs(&[""]));
    assert_eq!(pushes("git push -u origin main"), dirs(&[""]));
    assert_eq!(pushes("/usr/bin/git push"), dirs(&[""]));
}

#[test]
fn other_git_commands_are_not_pushes() {
    assert!(pushes("git status").is_empty());
    assert!(pushes("git commit -m 'git push later'").is_empty());
    assert!(pushes("echo git push").is_empty());
    assert!(pushes("git log --grep push").is_empty());
}

#[test]
fn pushes_after_other_commands_are_found() {
    assert_eq!(pushes("cargo test && git push"), dirs(&[""]));
    assert_eq!(
        pushes("git add -A; git commit -m x\ngit push origin HEAD"),
        dirs(&[""])
    );
    assert_eq!(pushes("make || git push | tee log"), dirs(&[""]));
}

#[test]
fn global_options_before_push_are_skipped() {
    assert_eq!(pushes("git -C repo push"), dirs(&["repo"]));
    assert_eq!(pushes("git -C a -C b push"), dirs(&["a/b"]));
    assert_eq!(pushes("git -c user.name=x --no-pager push"), dirs(&[""]));
    assert_eq!(pushes("git --git-dir=.git push"), dirs(&[""]));
    assert_eq!(pushes("git -C 'my repo' push"), dirs(&["my repo"]));
}

#[test]
fn environment_and_wrappers_before_git_are_skipped() {
    assert_eq!(pushes("GIT_SSH_COMMAND=ssh git push"), dirs(&[""]));
    assert_eq!(pushes("env FOO=1 git push"), dirs(&[""]));
    assert_eq!(pushes("command git push"), dirs(&[""]));
}

#[test]
fn every_push_is_found() {
    assert_eq!(pushes("git -C a push && git -C b push"), dirs(&["a", "b"]));
}
