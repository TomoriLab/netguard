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
    fs::write(dir.join("guard.cil"), []).unwrap();
    symlink("guard.cil", dir.join("link.cil")).unwrap();
    let cil = entries(&dir, "SELinux", "cil").unwrap();
    assert_eq!(cil.len(), 1);
    assert_eq!(cil[0].0, "guard.cil");
    let records = entries(&dir, "AppArmor", "apparmor").unwrap();
    fs::remove_dir_all(dir).unwrap();
    let names: Vec<_> = records.into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["a\"quoted.apparmor", "zeta.apparmor"]);
}
