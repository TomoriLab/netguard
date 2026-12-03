use super::*;
use std::os::unix::fs::symlink;
use std::sync::atomic::{AtomicU64, Ordering};

static FIXTURE_ID: AtomicU64 = AtomicU64::new(0);

struct Fixture {
    path: PathBuf,
    directory: File,
    target: Target,
}

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "netguard-instance-test-{}-{}",
            std::process::id(),
            FIXTURE_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        let directory = open_dir(&path).unwrap();
        Self {
            path,
            directory,
            target: Target::new("netns", "sample.policy").unwrap(),
        }
    }

    fn path(&self) -> PathBuf {
        self.path.join(directory_name(&self.target)).join(FILENAME)
    }

    fn change(&self, operation: Operation, updates: &Updates) -> Result<()> {
        change_in(&self.directory, &self.target, operation, updates, || Ok(()))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.path).unwrap();
    }
}

#[test]
fn settings_round_trip_and_bind_to_one_unit() {
    let target = Target::new("compose", "web").unwrap();
    let s = Settings {
        description: Some("웹 100%: API".into()),
        start_timeout: Some(12),
    };
    let text = s.render(&target);
    assert!(text.contains("Description=웹 100%%: API\n"));
    assert_eq!(Settings::parse(&target, &text).unwrap(), s);
    assert!(Settings::parse(&target, &text.replace("100%%", "100%")).is_err());
    assert!(Settings::parse(&target, &(text.clone() + "ExecStart=/bin/true\n")).is_err());
    assert!(Settings::parse(&Target::new("netns", "web").unwrap(), &text).is_err());
    for input in ["", " title", "title ", "x\ny", "x\\", "x\u{2028}y"] {
        assert!(
            Settings {
                description: Some(input.into()),
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    assert!(
        Settings {
            start_timeout: Some(0),
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn create_edit_reset_and_remove_preserve_adjacent_dropins() {
    let f = Fixture::new();
    assert!(f.change(Operation::Edit, &Updates::default()).is_err());
    f.change(
        Operation::Create,
        &Updates {
            description: Some(Some("first".into())),
            ..Default::default()
        },
    )
    .unwrap();
    let path = f.path();
    assert!(managed_in(&f.directory, &f.target));
    let other = path.with_file_name("90-local.conf");
    fs::write(&other, "[Unit]\nDescription=Local override\n").unwrap();
    assert!(f.change(Operation::Create, &Updates::default()).is_err());
    f.change(
        Operation::Edit,
        &Updates {
            description: None,
            start_timeout: Some(Some(30)),
        },
    )
    .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("Description=first\n") && text.contains("TimeoutStartSec=30s\n"));
    f.change(
        Operation::Edit,
        &Updates {
            description: Some(None),
            start_timeout: Some(None),
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        Settings::default().render(&f.target)
    );
    f.change(Operation::Remove, &Updates::default()).unwrap();
    assert!(!path.exists());
    assert!(other.is_file());
}

#[test]
fn foreign_files_and_links_are_preserved() {
    let f = Fixture::new();
    let path = f.path();
    let directory = path.parent().unwrap();
    fs::create_dir(directory).unwrap();
    let foreign = f.path.join("foreign");
    fs::write(&foreign, Settings::default().render(&f.target)).unwrap();
    symlink(&foreign, &path).unwrap();
    assert!(f.change(Operation::Remove, &Updates::default()).is_err());
    assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
    fs::remove_file(&path).unwrap();
    fs::hard_link(&foreign, &path).unwrap();
    assert!(f.change(Operation::Edit, &Updates::default()).is_err());
    assert!(!managed_in(&f.directory, &f.target));
    fs::remove_file(&path).unwrap();
    fs::write(&path, "[Unit]\nDescription=administrator file\n").unwrap();
    for operation in [Operation::Create, Operation::Edit, Operation::Remove] {
        assert!(f.change(operation, &Updates::default()).is_err());
    }
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "[Unit]\nDescription=administrator file\n"
    );
    fs::remove_file(&path).unwrap();
    fs::remove_dir(directory).unwrap();
    symlink(&f.path, directory).unwrap();
    assert!(f.change(Operation::Create, &Updates::default()).is_err());
    assert!(!f.path.join(FILENAME).exists());
}

#[test]
fn manager_failure_restores_previous_file_before_retrying_reload() {
    let f = Fixture::new();
    let path = f.path();
    let updates = Updates {
        description: Some(Some("new".into())),
        start_timeout: None,
    };
    for op in [Operation::Create, Operation::Edit, Operation::Remove] {
        if op == Operation::Edit {
            f.change(Operation::Create, &Updates::default()).unwrap();
        }
        let before = fs::read(&path).ok();
        let mut calls = 0;
        let error = change_in(&f.directory, &f.target, op, &updates, || {
            calls += 1;
            let current = fs::read(&path).ok();
            if calls == 1 {
                assert_ne!(before, current);
                return Err("test reload error".into());
            }
            assert_eq!(before, current);
            Ok(())
        })
        .unwrap_err()
        .to_string();
        assert_eq!(calls, 2);
        assert!(error.contains("restored the previous configuration"));
        assert_eq!(fs::read(&path).ok(), before);
    }
}

#[test]
fn rollback_does_not_overwrite_an_independent_edit() {
    let f = Fixture::new();
    let error = change_in(
        &f.directory,
        &f.target,
        Operation::Create,
        &Updates::default(),
        || {
            fs::write(f.path(), "# administrator modification\n")?;
            Err("test reload error".into())
        },
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("could not restore"));
    assert_eq!(
        fs::read_to_string(f.path()).unwrap(),
        "# administrator modification\n"
    );
}

#[test]
fn conflicting_lifecycle_lock_returns_an_error_without_waiting() {
    let f = Fixture::new();
    let second = open_dir(&f.path).unwrap();
    lock(&f.directory, || {
        assert!(
            lock(&second, || Ok(()))
                .unwrap_err()
                .to_string()
                .contains("in progress")
        );
        Ok(())
    })
    .unwrap();
}
