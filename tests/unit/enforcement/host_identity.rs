use super::*;
#[test]
fn excludes_unprivileged_uid_and_mapped_root() {
    let full = "0 0 4294967295\n";
    assert!(host_root("Uid: 0 0 0 0", full));
    assert!(!host_root("Uid: 0 1000 0 0", full));
    assert!(!host_root("Uid: 0 0 0 0", "0 1000 1\n1 200000 65536"));
}
