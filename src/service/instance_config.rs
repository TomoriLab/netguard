mod file;

use super::Target;
use crate::{Result, trusted_path};
use std::fs::{self, File};
use std::io::{ErrorKind, Result as IoResult};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

const SYSTEM_DIR: &str = "/etc/systemd/system";
const FILENAME: &str = "50-netguard.conf";
const NOFOLLOW: i32 = 0o400000;
const DIRECTORY: i32 = 0o200000;
const MAX_DESCRIPTION: usize = 256;

unsafe extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Operation {
    Create,
    Edit,
    Remove,
}

#[derive(Default)]
pub(crate) struct Updates {
    pub(crate) description: Option<Option<String>>,
    pub(crate) start_timeout: Option<Option<u32>>,
}

#[derive(Default, Clone, Debug, Eq, PartialEq)]
struct Settings {
    description: Option<String>,
    start_timeout: Option<u32>,
}

impl Settings {
    fn validate(&self) -> Result<()> {
        if self.description.as_ref().is_some_and(|value| {
            value.trim() != value
                || value.is_empty()
                || value.len() > MAX_DESCRIPTION
                || value
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '\\' | '\u{2028}' | '\u{2029}'))
        }) {
            return Err("description must be 1 to 256 UTF-8 bytes, with no surrounding whitespace, backslashes or control characters".into());
        }
        if self.start_timeout == Some(0) {
            return Err("start timeout must be a positive number of seconds".into());
        }
        Ok(())
    }

    fn updated(&self, updates: &Updates) -> Result<Self> {
        let mut next = self.clone();
        if let Some(description) = &updates.description {
            next.description.clone_from(description);
        }
        if let Some(timeout) = updates.start_timeout {
            next.start_timeout = timeout;
        }
        next.validate()?;
        Ok(next)
    }

    fn render(&self, target: &Target) -> String {
        let mut text = format!("# Managed by NetGuard for {}\n", target.unit());
        if let Some(description) = &self.description {
            text.push_str(&format!(
                "[Unit]\nDescription={}\n",
                description.replace('%', "%%")
            ));
        }
        if let Some(timeout) = self.start_timeout {
            text.push_str(&format!("[Service]\nTimeoutStartSec={timeout}s\n"));
        }
        text
    }

    fn parse(target: &Target, text: &str) -> Result<Self> {
        let mut settings = Self::default();
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("Description=") {
                settings.description = Some(value.replace("%%", "%"));
            }
            if let Some(value) = line.strip_prefix("TimeoutStartSec=") {
                settings.start_timeout = value.strip_suffix('s').and_then(|v| v.parse().ok());
            }
        }
        // A marker alone cannot establish ownership of arbitrary unit directives or a copied file.
        if settings.validate().is_err() || settings.render(target) != text {
            return Err("existing 50-netguard.conf is not the canonical NetGuard configuration for this instance".into());
        }
        Ok(settings)
    }
}

fn directory_name(target: &Target) -> String {
    format!("{}.d", target.unit())
}

pub(crate) fn path(target: &Target) -> PathBuf {
    Path::new(SYSTEM_DIR)
        .join(directory_name(target))
        .join(FILENAME)
}

fn fd_path(dir: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd()))
}

fn open_dir(path: &Path) -> IoResult<File> {
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(NOFOLLOW | DIRECTORY)
        .open(path)
}

fn trusted_directory(path: &Path) -> Result<File> {
    trusted_path::check(path, "systemd directory")?;
    let expected = fs::metadata(path)?;
    let directory = open_dir(&path.join("."))?;
    let actual = directory.metadata()?;
    if actual.dev() != expected.dev() || actual.ino() != expected.ino() {
        return Err(format!("systemd directory changed while opening {}", path.display()).into());
    }
    Ok(directory)
}

fn system_dir(create: bool) -> Result<File> {
    let path = Path::new(SYSTEM_DIR);
    if create && fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        let parent = trusted_directory(Path::new("/etc/systemd"))?;
        match fs::DirBuilder::new()
            .mode(0o755)
            .create(fd_path(&parent).join("system"))
        {
            Ok(()) => (),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    trusted_directory(path)
}

fn lock<T>(directory: &File, action: impl FnOnce() -> Result<T>) -> Result<T> {
    loop {
        // All NetGuard instance writers lock this stable directory inode without creating a lock file.
        if unsafe { flock(directory.as_raw_fd(), 2 | 4) } == 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        if error.kind() == ErrorKind::WouldBlock {
            return Err(
                "another NetGuard service operation is in progress; retry when it finishes".into(),
            );
        }
        if error.kind() != ErrorKind::Interrupted {
            return Err(error.into());
        }
    }
    // The calling function's owned file releases the lock when it goes out of scope.
    action()
}

pub(crate) fn with_lock<T>(action: impl FnOnce() -> Result<T>) -> Result<T> {
    let directory = trusted_directory(Path::new("/run/systemd/system"))?;
    lock(&directory, action)
}

fn instance_dir(root: &File, target: &Target, create: bool) -> Result<(File, bool)> {
    let dir_path = fd_path(root).join(directory_name(target));
    let created = if create {
        match fs::DirBuilder::new().mode(0o755).create(&dir_path) {
            Ok(()) => true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e.into()),
        }
    } else {
        false
    };
    let dir = open_dir(&dir_path)?;
    let info = dir.metadata()?;
    if info.uid() != root.metadata()?.uid() || info.mode() & 0o022 != 0 {
        return Err(format!("untrusted systemd drop-in directory for {}", target.unit()).into());
    }
    if created {
        dir.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    Ok((dir, created))
}

fn managed_in(root: &File, target: &Target) -> bool {
    instance_dir(root, target, false)
        .and_then(|(dir, _)| file::read(&dir, target))
        .is_ok_and(|entry| entry.is_some())
}

pub(crate) fn is_managed(target: &Target, candidate: &Path) -> Result<bool> {
    if candidate != path(target) {
        return Ok(false);
    }
    Ok(system_dir(false).is_ok_and(|root| managed_in(&root, target)))
}

pub(crate) fn registered() -> Result<Vec<Target>> {
    let Ok(root) = system_dir(false) else {
        // Runtime inventory remains available when no readable administrator unit directory exists.
        return Ok(Vec::new());
    };
    let mut result = Vec::new();
    for entry in fs::read_dir(fd_path(&root))? {
        let name = entry?.file_name();
        let Some(unit) = name.to_str().and_then(|n| n.strip_suffix(".d")) else {
            continue;
        };
        if let Some(target) = Target::from_unit(unit).filter(|t| managed_in(&root, t)) {
            result.push(target);
        }
    }
    Ok(result)
}

pub(crate) fn change(
    target: &Target,
    operation: Operation,
    updates: &Updates,
    validate: impl FnOnce() -> Result<()>,
    reload: impl FnMut() -> Result<()>,
) -> Result<()> {
    with_lock(|| {
        validate()?;
        let directory = system_dir(operation == Operation::Create)?;
        change_in(&directory, target, operation, updates, reload)
    })
}

fn change_in(
    root: &File,
    target: &Target,
    operation: Operation,
    updates: &Updates,
    mut reload: impl FnMut() -> Result<()>,
) -> Result<()> {
    let (dir, created) = match instance_dir(root, target, operation == Operation::Create) {
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == ErrorKind::NotFound) =>
        {
            return Err(format!("{} has no NetGuard instance configuration", target.unit()).into());
        }
        result => result?,
    };
    let result = update_file(&dir, target, operation, updates, &mut reload);
    if created && result.is_err() || operation == Operation::Remove && result.is_ok() {
        // rmdir preserves other drop-ins; an empty directory is also safe to leave behind.
        let _ = fs::remove_dir(fd_path(root).join(directory_name(target)));
    }
    result
}

fn update_file(
    dir: &File,
    target: &Target,
    operation: Operation,
    updates: &Updates,
    reload: &mut impl FnMut() -> Result<()>,
) -> Result<()> {
    let prior = file::read(dir, target)?;
    let next = match (operation, prior.as_ref()) {
        (Operation::Create, None) => Some(Settings::default().updated(updates)?),
        (Operation::Create, Some(_)) => {
            return Err(format!("{} is already registered", target.unit()).into());
        }
        (_, None) => {
            return Err(format!("{} has no NetGuard instance configuration", target.unit()).into());
        }
        (Operation::Edit, Some(old)) => Some(old.settings.updated(updates)?),
        (Operation::Remove, Some(_)) => None,
    };
    let mode = prior.as_ref().map_or(0o644, |entry| entry.mode);
    let applied = file::publish(dir, target, prior.as_ref(), next.as_ref(), mode)?;
    if let Err(error) = dir.sync_all().map_err(Into::into).and_then(|()| reload()) {
        let original = prior.as_ref().map(|entry| &entry.settings);
        if let Err(restore_error) = file::publish(dir, target, applied.as_ref(), original, mode)
            .and_then(|_| Ok(dir.sync_all()?))
        {
            return Err(format!("failed to activate instance configuration: {error}; could not restore the previous file: {restore_error}; inspect {} before retrying", path(target).display()).into());
        }
        if let Err(reload_error) = reload() {
            return Err(format!("failed to activate instance configuration: {error}; restored the previous file but systemd reload failed: {reload_error}; run systemctl daemon-reload").into());
        }
        return Err(format!("failed to activate instance configuration: {error}; restored the previous configuration").into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/service/instance_config.rs"]
mod tests;
