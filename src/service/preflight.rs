mod compose;

use super::{Kind, Target, manager};
use crate::{Result, policy_store, trusted_path};
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum State {
    Pass,
    Unknown,
    Fail,
}

impl State {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Unknown => "unknown",
            Self::Fail => "fail",
        }
    }
}

pub(crate) struct Check {
    pub(crate) id: &'static str,
    pub(crate) state: State,
    pub(crate) detail: String,
}

impl Check {
    fn new(id: &'static str, state: State, detail: impl Into<String>) -> Self {
        Self {
            id,
            state,
            detail: detail.into(),
        }
    }

    fn probe(id: &'static str, result: Result<String>) -> Self {
        match result {
            Ok(detail) => Self::new(id, State::Pass, detail),
            Err(error) => {
                let unknown = error.downcast_ref::<io::Error>().is_some_and(|e| {
                    matches!(
                        e.kind(),
                        ErrorKind::PermissionDenied | ErrorKind::Unsupported
                    )
                });
                Self::new(
                    id,
                    if unknown { State::Unknown } else { State::Fail },
                    error.to_string(),
                )
            }
        }
    }
}

fn unknown(message: &str) -> Box<dyn std::error::Error> {
    io::Error::new(ErrorKind::Unsupported, message).into()
}

fn open_config(path: &Path) -> Result<File> {
    trusted_path::check(path, "configuration path")?;
    let expected = fs::symlink_metadata(path)?;
    if !expected.is_file() {
        return Err(format!("expected a regular file at {}", path.display()).into());
    }
    // Nonblocking open also avoids waiting on a FIFO if an administrator replaces the file.
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(crate::linux_open::NONBLOCK)
        .open(path)?;
    let actual = file.metadata()?;
    if (actual.dev(), actual.ino()) != (expected.dev(), expected.ino()) {
        return Err(unknown("configuration file changed during inspection"));
    }
    Ok(file)
}

fn policy(path: &Path) -> Result<String> {
    // Check visibility separately since the policy compiler adds its own path and line diagnostics.
    let _readable = open_config(path)?;
    policy_store::files::compile_named(path.to_str().ok_or("invalid policy path")?)?;
    Ok(format!(
        "{} passed ownership and syntax checks",
        path.display()
    ))
}

fn network_mount(mounts: &[u8], path: &Path, inode: u64) -> bool {
    let root = format!("net:[{inode}]");
    mounts.split(|&b| b == b'\n').any(|line| {
        let mut fields = line.split(|&b| b == b' ');
        // The namespace handle must refer to the visible nsfs mount, even if mounts are stacked.
        fields.nth(3) == Some(root.as_bytes())
            && fields.next() == Some(path.as_os_str().as_encoded_bytes())
            && fields.any(|field| field == b"-")
            && fields.next() == Some(b"nsfs")
    })
}

fn namespace(path: &Path) -> Result<String> {
    let ns = fs::metadata(path)?;
    let mounts = fs::read("/proc/self/mountinfo")?;
    let current = fs::metadata("/proc/self/ns/net")?;
    if ns.dev() != current.dev() || !network_mount(&mounts, path, ns.ino()) {
        return Err(format!("{} is not a network namespace mount", path.display()).into());
    }
    let init = fs::metadata("/proc/1/ns/net").map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("cannot inspect PID 1's network namespace: {e}"),
        )
    })?;
    if (ns.dev(), ns.ino()) == (init.dev(), init.ino()) {
        return Err(format!("{} is PID 1's network namespace", path.display()).into());
    }
    Ok(format!(
        "{} is a network namespace mount distinct from PID 1",
        path.display()
    ))
}

fn at(path: &Path, check: fn(&Path) -> Result<String>) -> Result<String> {
    check(path).map_err(|error| {
        if let Some(io) = error.downcast_ref::<io::Error>() {
            return io::Error::new(io.kind(), format!("{}: {io}", path.display())).into();
        }
        error
    })
}

pub(crate) fn examine(target: &Target) -> Vec<Check> {
    let unit = match manager::inspect(target) {
        Ok(unit) => unit,
        Err(error) => {
            return vec![Check::new("template", State::Unknown, error.to_string())];
        }
    };
    let template = Check::probe(
        "template",
        unit.require_vendor_template()
            .map(|()| unit.fragment.clone()),
    );
    let verified = template.state == State::Pass;
    let mut checks = vec![template];
    if !verified {
        return checks;
    }
    let external = match unit.has_external_drop_ins() {
        Ok(external) => external,
        Err(error) => {
            checks.push(Check::new(
                "prerequisites",
                State::Unknown,
                error.to_string(),
            ));
            return checks;
        }
    };
    if external {
        checks.push(Check::new("prerequisites", State::Unknown, "systemd drop-ins may change the packaged startup requirements; inspect the effective unit with systemctl cat"));
        return checks;
    }

    match target.kind {
        Kind::Netns => {
            let policy_path =
                Path::new(policy_store::DEFAULT_DIR).join(format!("{}.policy", target.name));
            let ns_path = Path::new("/run/netns").join(&target.name);
            checks.push(Check::probe("policy", at(&policy_path, policy)));
            checks.push(Check::probe("namespace", at(&ns_path, namespace)));
        }
        Kind::Compose => compose::examine(target, &mut checks),
    }
    checks
}

#[cfg(test)]
#[path = "../../tests/unit/service/preflight.rs"]
mod tests;
