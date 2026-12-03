use crate::Result;
use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path};
use std::process::Command;

unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, argument: i32) -> i32;
}

const F_SETFD: i32 = 2;

fn require_elf(name: &str, executable: &File) -> Result<()> {
    let mut signature = [0; 4];
    if executable.read_at(&mut signature, 0)? != signature.len() || signature != *b"\x7fELF" {
        return Err(format!("{name} executable must be an ELF binary").into());
    }
    Ok(())
}

fn trusted_executable(name: &str, path: &Path) -> Result<File> {
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return Err(
            format!("{name} executable path must be absolute without parent components").into(),
        );
    }
    crate::trusted_path::check(path, &format!("{name} executable"))?;
    let resolved = fs::canonicalize(path)?;
    let expected = fs::metadata(&resolved)?;
    if !expected.is_file() || expected.uid() != 0 || expected.mode() & 0o022 != 0 {
        return Err(format!("untrusted {name} executable: {}", path.display()).into());
    }
    let executable = File::open(&resolved)?;
    let actual = executable.metadata()?;
    if actual.dev() != expected.dev() || actual.ino() != expected.ino() {
        return Err(format!(
            "{name} executable changed while opening: {}",
            path.display()
        )
        .into());
    }
    require_elf(name, &executable)?;
    Ok(executable)
}

pub(crate) fn trusted(paths: &[&str]) -> Result<Command> {
    let path = paths
        .iter()
        .map(Path::new)
        .find(|path| path.is_file())
        .ok_or_else(|| format!("system executable unavailable in {}", paths.join(" or ")))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("missing executable name")?;
    from_path(name, path)
}

pub(crate) fn from_path(name: &str, path: &Path) -> Result<Command> {
    let executable = trusted_executable(name, path)?;
    let mut command = Command::new(format!("/proc/self/fd/{}", executable.as_raw_fd()));
    command
        .arg0(path)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("LC_ALL", "C");

    // Keep the verified ELF inode pinned until exec.
    unsafe {
        command.pre_exec(move || {
            if fcntl(executable.as_raw_fd(), F_SETFD, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/unit/system_command.rs"]
mod tests;
