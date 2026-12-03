use crate::Result;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const STARTER: &str = "\
# NetGuard starter: restrict new connections in this workload's network namespace.
# Add only the peer addresses and ports required by the workload before applying.
# Example syntax: output allow tcp <destination-IP-or-CIDR> <port>
input default drop
output default drop
input log-drops
output log-drops
";
const FILENAME: &str = "starter.policy";
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn directory_fd(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

fn require_system_owner(info: &fs::Metadata, path: &Path) -> io::Result<()> {
    if info.uid() != 0 || info.mode() & 0o022 != 0 {
        return Err(io::Error::other(format!(
            "system policy path must be owned by root and writable only by its owner: {path:?}"
        )));
    }
    Ok(())
}

fn directory(path: &Path, create: bool) -> io::Result<(File, bool)> {
    let mut parent = File::open("/")?;
    let mut walked = PathBuf::from("/");
    let absolute = std::path::absolute(if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    })?;
    let store = Path::new(super::DEFAULT_DIR);
    for component in absolute.components() {
        let name = match component {
            Component::ParentDir => {
                walked.pop();
                std::ffi::OsStr::new("..")
            }
            Component::Normal(name) => {
                walked.push(name);
                name
            }
            _ => continue,
        };
        if walked == store
            && !crate::linux_identity::host_root(
                &fs::read_to_string("/proc/self/status")?,
                &fs::read_to_string("/proc/self/uid_map")?,
            )
        {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "writing system policies requires host root",
            ));
        }
        let child = directory_fd(&parent).join(name);
        if create {
            match fs::DirBuilder::new()
                .mode(if walked.starts_with(store) {
                    0o755
                } else {
                    0o777
                })
                .create(&child)
            {
                Ok(()) => (),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
        }
        let expected = fs::symlink_metadata(&child)?;
        if !expected.is_dir() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("expected a directory, not a link or file: {name:?}"),
            ));
        }
        // Pin the verified directory before creating its children.
        let next = File::open(child.join("."))?;
        let actual = next.metadata()?;
        if actual.dev() != expected.dev() || actual.ino() != expected.ino() {
            return Err(io::Error::other(format!(
                "directory changed while opening {name:?}"
            )));
        }
        if walked.starts_with(store) {
            require_system_owner(&actual, &walked)?;
        }
        parent = next;
    }
    Ok((parent, walked.starts_with(store)))
}

fn existing(target: &Path, display: &str, system: bool) -> Result<String> {
    let expected = fs::symlink_metadata(target)?;
    if !expected.is_file() {
        return Err(format!("expected an existing regular file at {display:?}").into());
    }
    let mut file = File::open(target)?;
    let actual = file.metadata()?;
    if actual.dev() != expected.dev() || actual.ino() != expected.ino() {
        return Err(format!("file changed while opening {display:?}").into());
    }
    if system {
        require_system_owner(&actual, Path::new(display))?;
    }
    let mut source = String::new();
    file.read_to_string(&mut source)?;
    crate::network_policy::compile_source(display, &source)
}

pub(crate) fn compile_named(path: &str) -> Result<String> {
    let absolute = std::path::absolute(path)?;
    for parent in absolute.ancestors().skip(1) {
        let metadata =
            fs::symlink_metadata(parent).map_err(|error| format!("{parent:?}: {error}"))?;
        if !metadata.is_dir() {
            return Err(format!("expected a real directory at {parent:?}").into());
        }
        require_system_owner(&metadata, parent)?;
    }
    existing(&absolute, path, true).map_err(|error| format!("{path}: {error}").into())
}

fn initialize(dir: &Path) -> Result<bool> {
    let (parent, system) = directory(dir, true)?;
    let folder = directory_fd(&parent);
    let target = folder.join(FILENAME);
    let destination = dir.join(FILENAME);
    let display = destination.to_str().ok_or("expected a UTF-8 directory")?;
    match fs::symlink_metadata(&target) {
        Ok(_) => {
            existing(&target, display, system)?;
            return Ok(false);
        }
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    match publish(&folder, &target, STARTER, system) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            existing(&target, display, system)?;
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

fn publish(folder: &Path, target: &Path, content: &str, system: bool) -> io::Result<()> {
    for _ in 0..32 {
        let number = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary = folder.join(format!(".netguard-init.{}.{}", std::process::id(), number));
        if temporary == target {
            continue;
        }
        let mut file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(if system { 0o644 } else { 0o600 })
            .open(&temporary)
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let result = (|| {
            file.write_all(content.as_bytes())?;
            file.sync_all()?;
            // The destination appears complete and an existing directory entry wins every race.
            fs::hard_link(&temporary, target)
        })();
        fs::remove_file(&temporary)?;
        return result;
    }
    Err(io::Error::other(
        "could not reserve a temporary file in the destination directory",
    ))
}

pub(crate) fn write_new(path: &Path, content: &str) -> io::Result<()> {
    let bytes = path.as_os_str().as_encoded_bytes();
    if bytes.ends_with(b"/") || bytes.ends_with(b"/.") {
        return Err(io::Error::new(
            ErrorKind::InvalidInput,
            "expected an output filename",
        ));
    }
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidInput, "expected an output filename"))?;
    let (parent, system) = directory(path.parent().unwrap_or(Path::new(".")), false)?;
    let folder = directory_fd(&parent);
    publish(&folder, &folder.join(name), content, system)
}

fn quote(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
}

fn next_commands(executable: &Path, dir: &Path, system_default: bool) -> String {
    let program = quote(executable);
    let list = if system_default {
        format!("{program} list")
    } else {
        format!("{program} list -- {}", quote(dir))
    };
    format!(
        "  {list}\n  {program} render {}",
        quote(&dir.join(FILENAME))
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let dir = match args {
        [] => super::policy_dir(),
        [path] if !path.is_empty() && !path.starts_with('-') => PathBuf::from(path),
        _ => return Err("usage: netguard init [DIR] (prefix a leading '-' with ./)".into()),
    };
    let program = std::env::args_os()
        .next()
        .unwrap_or_else(|| "netguard".into());
    let executable = Path::new(&program);
    let system = dir == Path::new(super::DEFAULT_DIR);
    let created = initialize(&dir).map_err(|error| {
        let denied = error.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == ErrorKind::PermissionDenied);
        if system && denied {
            let command = quote(executable);
            format!("cannot initialize {dir:?}: {error}. Use sudo {command} init /etc/netguard or {command} init ./policies for a user-owned copy.")
        } else {
            format!("cannot initialize {dir:?}: {error}")
        }
    })?;
    let state = if created {
        "Created"
    } else {
        "Verified existing policy"
    };
    println!("{state} {}", quote(&dir.join(FILENAME)));
    let commands = next_commands(executable, &dir, args.is_empty() && system);
    println!("{commands}");
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/policy_store/files.rs"]
mod tests;
