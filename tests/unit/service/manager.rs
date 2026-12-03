use super::property_paths;
use std::path::PathBuf;

#[test]
fn systemd_paths_preserve_quoted_spaces_and_escaped_characters() {
    assert_eq!(
        property_paths(r#"/usr/lib/systemd/system "/etc/a b/\$cost\"x.conf""#).unwrap(),
        [
            PathBuf::from("/usr/lib/systemd/system"),
            PathBuf::from("/etc/a b/$cost\"x.conf")
        ]
    );
    assert!(property_paths("").unwrap().is_empty());
}

#[test]
fn unexpected_path_encodings_fail_closed() {
    for list in [
        r#""/etc/unfinished"#,
        "relative",
        "/etc/a\n/b",
        r#""/etc/a\012b""#,
    ] {
        assert!(property_paths(list).is_err(), "{list:?}");
    }
}
