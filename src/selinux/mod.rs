pub(crate) mod generate;

use crate::Result;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

fn enforce_mount(line: &str) -> Option<(&str, PathBuf)> {
    let (mount, filesystem) = line.split_once(" - ")?;
    if filesystem.split_whitespace().next()? != "selinuxfs" {
        return None;
    }
    let mut fields = mount.split_ascii_whitespace();
    let id = fields.next()?;
    let root = fields.nth(2)?;
    // Linux mountinfo escapes whitespace and backslashes in path fields.
    let path = PathBuf::from(
        fields
            .next()?
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\"),
    );
    match root {
        "/" => Some((id, path.join("enforce"))),
        "/enforce" => Some((id, path)),
        _ => None,
    }
}

fn mode(value: &[u8]) -> Result<&'static str> {
    match value {
        b"1" | b"1\n" => Ok("enforcing"),
        b"0" | b"0\n" => Ok("permissive"),
        _ => Err("invalid SELinux kernel enforcement flag".into()),
    }
}

fn global_mode() -> Result<&'static str> {
    let mounts = fs::read("/proc/self/mountinfo")?;
    let mut last_error = None;
    for (mount_id, path) in mounts
        .split(|&b| b == b'\n')
        .filter_map(|line| enforce_mount(std::str::from_utf8(line).ok()?))
    {
        let mut file = match File::open(&path) {
            Ok(file) => file,
            Err(error) => {
                last_error = Some(error);
                continue;
            }
        };
        // A nested bind can hide the kernel entry. Check the opened descriptor's mount.
        let fdinfo = fs::read_to_string(format!("/proc/self/fdinfo/{}", file.as_raw_fd()))?;
        if !fdinfo.lines().any(|line| {
            line.strip_prefix("mnt_id:")
                .is_some_and(|id| id.trim() == mount_id)
        }) {
            continue;
        }
        let mut value = Vec::new();
        file.read_to_end(&mut value)?;
        return mode(&value);
    }
    if let Some(error) = last_error {
        return Err(format!("cannot open SELinux kernel enforcement flag: {error}").into());
    }
    Err("no visible selinuxfs enforcement flag".into())
}

fn valid_type(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(|&b| b.is_ascii_alphabetic() || b == b'_')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.'))
}

fn context_type(context: &str) -> Result<&str> {
    let context = context.trim_end_matches(['\0', '\n']);
    let mut parts = context.splitn(4, ':');
    let (Some(user), Some(role), Some(kind)) = (parts.next(), parts.next(), parts.next()) else {
        return Err("invalid current SELinux context".into());
    };
    if user.is_empty()
        || role.is_empty()
        || !valid_type(kind)
        || parts.next() == Some("")
        || context.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("invalid current SELinux context".into());
    }
    Ok(kind)
}

fn current_type() -> Result<String> {
    let context = fs::read_to_string("/proc/self/attr/selinux/current")
        .or_else(|error| match error.kind() {
            io::ErrorKind::NotFound => fs::read_to_string("/proc/self/attr/current"),
            _ => Err(error),
        })
        .map_err(|error| format!("cannot read current SELinux context: {error}"))?;
    Ok(context_type(&context)?.to_owned())
}

pub(crate) fn require_type(expected: &str) -> Result<()> {
    if !valid_type(expected) {
        return Err("invalid SELinux type name".into());
    }
    if global_mode()? != "enforcing" {
        return Err("SELinux must be in global enforcing mode".into());
    }
    let actual = current_type()?;
    if actual != expected {
        return Err(format!("expected SELinux type '{expected}', found '{actual}'").into());
    }
    Ok(())
}

pub(crate) fn diagnostic() -> String {
    match global_mode() {
        Ok(mode) => match current_type() {
            Ok(kind) => format!("{mode}, process type: {kind}"),
            Err(error) => format!("{mode}, process type unavailable ({error})"),
        },
        Err(error) => format!("unavailable ({error})"),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/selinux/runtime.rs"]
mod tests;
