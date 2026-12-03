use super::*;
use std::os::unix::fs::symlink;

#[test]
fn inventories_regular_files_without_reading_their_contents() {
    let dir = std::env::temp_dir().join(format!("netguard-aa-list-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("zeta.apparmor"), [0xff]).unwrap();
    fs::write(dir.join("a\"quoted.apparmor"), []).unwrap();
    fs::write(dir.join("other.policy"), []).unwrap();
    fs::create_dir(dir.join("subdir.apparmor")).unwrap();
    symlink("zeta.apparmor", dir.join("link.apparmor")).unwrap();
    let records = entries(&dir).unwrap();
    fs::remove_dir_all(dir).unwrap();
    let names: Vec<_> = records.into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["a\"quoted.apparmor", "zeta.apparmor"]);
}
