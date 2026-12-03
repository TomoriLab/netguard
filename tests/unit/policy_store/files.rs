use super::*;
use std::os::unix::fs::symlink;
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "netguard-init-test.{}.{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn creates_complete_deny_policy_once_even_for_concurrent_callers() {
    let fixture = Fixture::new();
    let path = fixture.0.join("nested/policies");
    let successes = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| initialize(&path).unwrap()))
            .collect();
        threads
            .into_iter()
            .map(|t| t.join().unwrap() as usize)
            .sum::<usize>()
    });
    assert_eq!(successes, 1);
    assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(path.join(FILENAME)).unwrap(), STARTER);
    let table = crate::network_policy::compile_source("test", STARTER).unwrap();
    assert_eq!(table.matches("policy drop;").count(), 2);
    assert_eq!(table.matches("log prefix").count(), 2);
}
#[test]
fn preserves_existing_content_and_refuses_symlinks() {
    let fixture = Fixture::new();
    let target = fixture.0.join(FILENAME);
    fs::write(
        &target,
        "# existing\ninput default drop\noutput default accept",
    )
    .unwrap();
    assert!(!initialize(&fixture.0).unwrap());
    assert!(fs::read_to_string(&target).unwrap().ends_with("accept"));
    fs::write(&target, "invalid").unwrap();
    assert!(initialize(&fixture.0).is_err());
    assert_eq!(fs::read_to_string(&target).unwrap(), "invalid");
    symlink(&fixture.0, fixture.0.join("link")).unwrap();
    assert!(initialize(&fixture.0.join("link")).is_err());
    fs::remove_file(&target).unwrap();
    let outside = fixture.0.join("must-not-exist");
    symlink(&outside, &target).unwrap();
    assert!(initialize(&fixture.0).is_err());
    assert!(!outside.exists());
}
#[test]
fn generated_output_requires_an_existing_directory_and_never_replaces_files() {
    let fixture = Fixture::new();
    let target = fixture.0.join("group.policy");
    write_new(&target, "first").unwrap();
    assert_eq!(
        write_new(&target, "second").unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read_to_string(target).unwrap(), "first");
    assert_eq!(
        write_new(&fixture.0.join("missing/group.policy"), "third")
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
}
#[test]
fn followup_commands_run_with_a_quoted_executable_and_directory() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    let fixture = Fixture::new();
    let name = fixture.0.join("team's tool");
    fs::write(&name, "#!/bin/sh\nprintf '[%s]\\n' \"$@\"\n").unwrap();
    fs::set_permissions(&name, fs::Permissions::from_mode(0o700)).unwrap();
    let script = next_commands(&name, Path::new("team's policies"), false);
    let result = Command::new("/bin/sh")
        .args(["-ec", &script])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "[list]\n[--]\n[team's policies]\n[render]\n[team's policies/starter.policy]\n"
    );
    fs::create_dir(fixture.0.join("subdir")).unwrap();
    let output = fixture.0.join("subdir/../new.policy");
    write_new(&output, STARTER).unwrap();
    assert_eq!(
        fs::read_to_string(fixture.0.join("new.policy")).unwrap(),
        STARTER
    );
}
#[test]
fn quotes_quotes_and_spaces_for_posix_shell() {
    assert_eq!(quote(Path::new("team's files")), "'team'\\''s files'");
}
