mod docker;
mod watch;

use crate::{Result, enforcement, profile_name, trusted_path};
use docker::DockerTarget;
use std::ffi::{c_int, c_ulong};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

const CLONE_NEWNET: c_int = 0x40000000;
const NS_GET_NSTYPE: c_ulong = 0xb703;
const O_NOFOLLOW: c_int = 0o400000;
const O_NONBLOCK: c_int = 0o4000;

unsafe extern "C" {
    fn setns(fd: c_int, nstype: c_int) -> c_int;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

enum Target<'a> {
    Netns(&'a str),
    Docker(DockerTarget<'a>),
}

struct Request<'a> {
    target: Target<'a>,
    policy: &'a str,
    uid: Option<u32>,
    action: &'static str,
}

impl<'a> Request<'a> {
    fn resolve(&self) -> Result<File> {
        match &self.target {
            Target::Netns(name) => named_namespace(name),
            Target::Docker(target) => docker::namespace(target, self.uid),
        }
    }

    fn parse(args: &'a [String]) -> Result<Self> {
        let (target, flags) = match args {
            [kind, name, flags @ ..] if kind == "netns" && profile_name::is_valid(name) => {
                (Target::Netns(name.as_str()), flags)
            }
            [kind, container, flags @ ..] if kind == "container" => {
                (Target::Docker(DockerTarget::Container(container)), flags)
            }
            [kind, project, service, flags @ ..] if kind == "compose" => (
                Target::Docker(DockerTarget::Compose { project, service }),
                flags,
            ),
            _ => return Err("expected 'adopt netns NAME', 'adopt container NAME_OR_ID' or 'adopt compose PROJECT SERVICE'. See 'netguard help adopt'.".into()),
        };
        let mut uid = None;
        let mut policy = None;
        let mut action = None;
        let mut flags = flags.iter().map(String::as_str);
        while let Some(flag) = flags.next() {
            match flag {
                "--policy" if policy.is_none() => {
                    let reference = flags.next().ok_or("--policy requires @NAME")?;
                    let name = reference
                        .strip_prefix('@')
                        .ok_or("--policy requires @NAME")?;
                    crate::policy_store::named_path(name, "policy")?;
                    policy = Some(reference);
                }
                "--docker-uid" if uid.is_none() && matches!(target, Target::Docker(_)) => {
                    uid = Some(flags.next().and_then(|n| n.parse::<u32>().ok())
                        .filter(|&n| n != 0 && n != u32::MAX)
                        .ok_or("--docker-uid requires the nonzero host UID of the rootless Docker owner")?);
                }
                "--check" | "--apply" | "--status" | "--guard" if action.is_none() => {
                    action = Some(match flag {
                        "--apply" => "apply",
                        "--guard" => "guard",
                        "--status" => "status",
                        _ => "check",
                    });
                }
                _ => {
                    return Err(
                        format!("unknown, repeated or conflicting adopt option: {flag:?}").into(),
                    );
                }
            }
        }
        Ok(Self {
            target,
            policy: policy.ok_or("adopt requires --policy @NAME")?,
            uid,
            action: action.unwrap_or("check"),
        })
    }
}

fn named_namespace(name: &str) -> Result<File> {
    let directory = Path::new("/run/netns");
    trusted_path::check(directory, "named network namespace directory")?;
    let path = directory.join(name);
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(O_NOFOLLOW | O_NONBLOCK)
        .open(&path)
        .map_err(|e| {
            format!(
                "cannot open named network namespace {}: {e}",
                path.display()
            )
        })?)
}

fn enter(namespace: &File) -> Result<u64> {
    let fd = namespace.as_raw_fd();
    // nsfs reports the namespace type for this pinned file, independently of its pathname.
    if unsafe { ioctl(fd, NS_GET_NSTYPE) } != CLONE_NEWNET {
        return Err("target is not a Linux network namespace".into());
    }
    let target = namespace.metadata()?;
    for (path, description) in [
        ("/proc/1/ns/net", "PID 1's"),
        ("/proc/self/ns/net", "the caller's"),
    ] {
        let current = fs::metadata(path)?;
        if (target.dev(), target.ino()) == (current.dev(), current.ino()) {
            return Err(format!("refusing to adopt {description} network namespace").into());
        }
    }
    // Only this single-threaded CLI invocation enters the network namespace. Its host user namespace is retained.
    if unsafe { setns(fd, CLONE_NEWNET) } == -1 {
        return Err(format!(
            "cannot enter target network namespace: {}",
            io::Error::last_os_error()
        )
        .into());
    }
    Ok(target.ino())
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let request = Request::parse(args)?;
    enforcement::require_authority()?;
    if request.action == "guard" {
        return watch::run(&request);
    }
    let namespace = request.resolve()?;
    let inode = enter(&namespace)?;
    enforcement::execute(request.action, request.policy)?;
    if request.action != "status" {
        println!(
            "{}: {} succeeded in network namespace {inode}",
            request.policy, request.action
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/adoption/arguments.rs"]
mod tests;
