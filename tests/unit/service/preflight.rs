use super::{Check, State, compose::parse_project_dir, network_mount};
use std::io::{self, ErrorKind};
use std::path::Path;

#[test]
fn only_visible_network_namespace_mounts_match() {
    let mounts = b"12 5 0:4 mnt:[40] /run/netns/a rw - nsfs nsfs rw\n21 5 0:4 net:[42] /run/netns/a rw shared:3 - nsfs nsfs rw\n";
    assert!(network_mount(mounts, Path::new("/run/netns/a"), 42));
    assert!(!network_mount(mounts, Path::new("/run/netns/a"), 40));
    assert!(!network_mount(mounts, Path::new("/run/netns/b"), 42));
    assert!(!network_mount(
        b"21 5 0:4 net:[42] /run/netns/a rw - tmpfs tmpfs rw",
        Path::new("/run/netns/a"),
        42
    ));
}

#[test]
fn instance_environment_handles_quoted_paths_and_last_assignment() {
    assert_eq!(
        parse_project_dir("OTHER=/test\n# comment\n").unwrap(),
        Path::new("/opt/netguard")
    );
    assert_eq!(
        parse_project_dir("NETGUARD_PROJECT_DIR=/old\nNETGUARD_PROJECT_DIR=\"/opt/net guard\"\n")
            .unwrap(),
        Path::new("/opt/net guard")
    );
    assert_eq!(
        parse_project_dir("NETGUARD_PROJECT_DIR='/opt/net guard'\n").unwrap(),
        Path::new("/opt/net guard")
    );
}

#[test]
fn unsupported_assignments_never_print_other_values() {
    for source in [
        "OTHER='sensitive\nNETGUARD_PROJECT_DIR=/false\n'",
        "OTHER=sensitive\\\nNETGUARD_PROJECT_DIR=/false",
        "# sensitive\\\nNETGUARD_PROJECT_DIR=/false",
        "# sensitive\u{0}\nNETGUARD_PROJECT_DIR=/false",
        "OTHER=sensitive\u{ffff}\nNETGUARD_PROJECT_DIR=/false",
        "NETGUARD_PROJECT_DIR=sensitive",
    ] {
        let error = parse_project_dir(source).unwrap_err();
        assert!(!error.to_string().contains("sensitive"));
        assert!(Check::probe("project-directory", Err(error)).state == State::Unknown);
    }
}

#[test]
fn denied_inspections_are_inconclusive() {
    let denied = io::Error::from(ErrorKind::PermissionDenied);
    assert!(Check::probe("policy", Err(denied.into())).state == State::Unknown);
    let missing = io::Error::from(ErrorKind::NotFound);
    assert!(Check::probe("policy", Err(missing.into())).state == State::Fail);
}
