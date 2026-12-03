use super::ioctl;
use crate::{Result, system_command, trusted_path};
use std::ffi::{c_int, c_ulong};
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

unsafe extern "C" {
    fn setgroups(count: usize, groups: *const u32) -> c_int;
    fn setresgid(real: u32, effective: u32, saved: u32) -> c_int;
    fn setresuid(real: u32, effective: u32, saved: u32) -> c_int;
    fn prctl(option: c_int, ...) -> c_int;
}

pub(super) enum DockerTarget<'a> {
    Container(&'a str),
    Compose { project: &'a str, service: &'a str },
}

struct Client {
    endpoint: String,
    credentials: Option<(u32, u32)>,
}

fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 255
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

impl DockerTarget<'_> {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Container(value) if identifier(value) => Ok(()),
            Self::Compose { project, service }
                if identifier(project)
                    && identifier(service)
                    && !project.bytes().any(|c| c.is_ascii_uppercase() || c == b'.') =>
            {
                Ok(())
            }
            _ => Err("invalid Docker container name, ID or Compose project/service name".into()),
        }
    }
}

fn full_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn compose_id(output: &str) -> Result<&str> {
    let mut lines = output.lines();
    match (lines.next(), lines.next()) {
        (Some(id), None) if full_id(id) => Ok(id),
        (None, _) => Err("no running container matches this Compose project and service".into()),
        (_, Some(_)) => Err("multiple running containers match this Compose service; select a replica with 'adopt container NAME_OR_ID'".into()),
        _ => Err("Docker returned an invalid container ID".into()),
    }
}

// Limit the time and bytes a local daemon can consume for a single discovery query.
fn query(command: &mut Command, source: &str) -> Result<String> {
    let (mut reader, writer) = UnixStream::pair()?;
    reader.set_nonblocking(true)?;
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .spawn()?;
    // Command retains its configured stdout until replaced.
    command.stdout(Stdio::null());
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut bytes = Vec::new();
    let mut buffer = [0; 4096];
    let mut eof = false;
    let result = loop {
        if Instant::now() >= deadline {
            break Err(format!("{source} timed out").into());
        }
        if !eof {
            match reader.read(&mut buffer) {
                Ok(0) => eof = true,
                Ok(n) if bytes.len() + n <= 16384 => {
                    bytes.extend_from_slice(&buffer[..n]);
                    continue;
                }
                Ok(_) => break Err(format!("{source} response is too large").into()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => (),
                Err(e) => break Err(e.into()),
            }
        }
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => break Err(format!("{source} failed ({status}); verify the local daemon, account and selected container").into()),
            Ok(Some(_)) if eof => break Ok(String::from_utf8(bytes)?),
            Err(e) => break Err(e.into()),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn primary_group(record: &str, uid: u32) -> Result<u32> {
    let line = record.strip_suffix('\n').unwrap_or(record);
    let fields: Vec<_> = line.split(':').collect();
    let [name, _, account_uid, primary_gid, _, _, _] = fields.as_slice() else {
        return Err("invalid passwd record for the rootless Docker owner".into());
    };
    if name.is_empty() || line.contains('\n') || account_uid.parse::<u32>().ok() != Some(uid) {
        return Err("passwd lookup did not return the requested Docker owner".into());
    }
    primary_gid
        .parse::<u32>()
        .ok()
        .filter(|&gid| gid != u32::MAX)
        .ok_or_else(|| "invalid primary GID for the rootless Docker owner".into())
}

fn owner_group(uid: u32) -> Result<u32> {
    let mut getent = system_command::trusted(&["/usr/bin/getent", "/bin/getent"])?;
    let record = query(
        getent.args(["passwd", &uid.to_string()]),
        "Docker owner account lookup",
    )?;
    primary_group(&record, uid)
}

impl Client {
    fn connect(uid: Option<u32>) -> Result<Self> {
        let (socket, credentials) = if let Some(uid) = uid {
            if uid == 0 || uid == u32::MAX {
                return Err("invalid rootless Docker owner UID".into());
            }
            trusted_path::check(Path::new("/run/user"), "rootless Docker runtime directory")?;
            let dir = PathBuf::from(format!("/run/user/{uid}"));
            let info = fs::symlink_metadata(&dir)?;
            if !info.is_dir() || info.uid() != uid || info.mode() & 0o022 != 0 {
                return Err(
                    "rootless Docker runtime directory must be private to its owner".into(),
                );
            }
            let gid = owner_group(uid)?;
            (dir.join("docker.sock"), Some((uid, gid)))
        } else {
            trusted_path::check(Path::new("/run"), "Docker runtime directory")?;
            (PathBuf::from("/run/docker.sock"), None)
        };
        let info = fs::symlink_metadata(&socket).map_err(|e| {
            format!(
                "cannot inspect local Docker socket {}: {e}",
                socket.display()
            )
        })?;
        if !info.file_type().is_socket() || info.uid() != uid.unwrap_or(0) {
            return Err(
                "local Docker endpoint must be a Unix socket owned by the selected daemon account"
                    .into(),
            );
        }
        Ok(Self {
            endpoint: format!("unix://{}", socket.display()),
            credentials,
        })
    }

    fn command(&self) -> Result<Command> {
        let mut command = system_command::trusted(&["/usr/bin/docker", "/bin/docker"])?;
        // procfs contains no Docker config.json. Ignore caller-controlled contexts and credentials.
        command.current_dir("/").args([
            "--config",
            "/proc/self",
            "--host",
            &self.endpoint,
            "container",
        ]);
        if let Some((uid, gid)) = self.credentials {
            // Only the socket owner's credentials may interact with a user-controlled Docker daemon.
            unsafe {
                command.pre_exec(move || {
                    if prctl(38, 1 as c_ulong, 0 as c_ulong, 0 as c_ulong, 0 as c_ulong) == -1
                        || setgroups(0, std::ptr::null()) == -1
                        || setresgid(gid, gid, gid) == -1
                        || setresuid(uid, uid, uid) == -1
                    {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        Ok(command)
    }

    fn inspect(&self, target: &DockerTarget<'_>) -> Result<Container> {
        const FORMAT: &str = "{{.Id}}|{{.State.Pid}}|{{.State.Status}}|{{.State.StartedAt}}|{{.HostConfig.NetworkMode}}|{{.NetworkSettings.SandboxKey}}";
        let mut format = FORMAT.to_string();
        let selection;
        let selector = match target {
            DockerTarget::Container(value) => *value,
            DockerTarget::Compose { project, service } => {
                let mut list = self.command()?;
                selection = query(
                    list.args([
                        "ls",
                        "--no-trunc",
                        "--format",
                        "{{.ID}}",
                        "--filter",
                        "status=running",
                        "--filter",
                        &format!("label=com.docker.compose.project={project}"),
                        "--filter",
                        &format!("label=com.docker.compose.service={service}"),
                        "--filter",
                        "label=com.docker.compose.oneoff=False",
                        "--filter",
                        "label=com.docker.compose.config-hash",
                    ]),
                    "Docker Compose service lookup",
                )?;
                format.push_str(concat!(
                    r#"|{{index .Config.Labels "com.docker.compose.project"}}"#,
                    r#"|{{index .Config.Labels "com.docker.compose.service"}}"#,
                    r#"|{{index .Config.Labels "com.docker.compose.oneoff"}}"#,
                ));
                compose_id(&selection)?
            }
        };
        let mut inspect = self.command()?;
        let output = query(
            inspect.args(["inspect", "--format", &format, "--", selector]),
            "Docker container inspection",
        )?;
        let container = Container::parse(&output, target)?;
        if full_id(selector) && selector != container.id {
            return Err("Docker resolved a different container ID".into());
        }
        Ok(container)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Container {
    id: String,
    pid: u32,
    started: String,
    mode: String,
    sandbox: String,
}

impl Container {
    fn parse(output: &str, target: &DockerTarget<'_>) -> Result<Self> {
        let line = output.strip_suffix('\n').unwrap_or(output);
        if line.bytes().any(|c| c.is_ascii_control()) {
            return Err("invalid characters in Docker inspection".into());
        }
        let fields: Vec<_> = line.split('|').collect();
        let [id, pid, status, started, mode, sandbox, labels @ ..] = fields.as_slice() else {
            return Err("incomplete Docker inspection".into());
        };
        match target {
            DockerTarget::Container(_) if labels.is_empty() => (),
            DockerTarget::Compose { project, service }
                if labels == [*project, *service, "False"] => {}
            _ => {
                return Err(
                    "Docker inspection does not match the selected project and service".into(),
                );
            }
        }
        if *status != "running" {
            return Err("the selected container must be running".into());
        }
        if *mode == "host" {
            return Err("refusing a container with host network mode".into());
        }
        if mode.starts_with("container:") || mode.starts_with("service:") {
            return Err("container shares another container's network namespace; adopt the network-owning container by ID (rules cover all sharers)".into());
        }
        let pid = pid
            .parse::<u32>()
            .ok()
            .filter(|&p| p > 1 && p <= i32::MAX as u32)
            .ok_or("Docker returned an invalid container PID")?;
        if !full_id(id) || started.is_empty() || mode.is_empty() {
            return Err("invalid container identity, start time or network mode".into());
        }
        Ok(Self {
            id: id.to_string(),
            pid,
            started: started.to_string(),
            mode: mode.to_string(),
            sandbox: sandbox.to_string(),
        })
    }
}

fn same_inode(first: &Metadata, second: &Metadata) -> bool {
    first.dev() == second.dev() && first.ino() == second.ino()
}

fn verify_owner(namespace: &File, uid: u32) -> Result<()> {
    const NS_GET_USERNS: c_ulong = 0xb701;
    const NS_GET_OWNER_UID: c_ulong = 0xb704;
    // nsfs returns a new descriptor for the user namespace that owns this exact network namespace.
    let raw = unsafe { ioctl(namespace.as_raw_fd(), NS_GET_USERNS) };
    if raw < 0 {
        return Err(format!(
            "cannot verify network namespace ownership: {}",
            io::Error::last_os_error()
        )
        .into());
    }
    let owner_ns = unsafe { File::from_raw_fd(raw) };
    if same_inode(&owner_ns.metadata()?, &fs::metadata("/proc/self/ns/user")?) {
        return Err("refusing host-owned network namespace for a rootless Docker target".into());
    }
    let mut owner: u32 = 0;
    if unsafe { ioctl(owner_ns.as_raw_fd(), NS_GET_OWNER_UID, &mut owner) } < 0 || owner != uid {
        return Err("network namespace owner does not match --docker-uid".into());
    }
    Ok(())
}

pub(super) fn namespace(target: &DockerTarget<'_>, uid: Option<u32>) -> Result<File> {
    target.validate()?;
    let client = Client::connect(uid)?;
    let before = client.inspect(target)?;
    let pid_ns = format!("/proc/{}/ns/net", before.pid);
    let namespace = File::open(&pid_ns)
        .map_err(|e| format!("cannot pin the Docker-reported PID's network namespace: {e}"))?;
    let pinned = namespace.metadata()?;
    if let Some(uid) = uid {
        verify_owner(&namespace, uid)?;
    } else {
        // The daemon's sandbox and its advertised PID must identify the same host-visible namespace.
        let sandbox = Path::new(&before.sandbox);
        if !sandbox.is_absolute()
            || !same_inode(
                &pinned,
                &fs::metadata(sandbox)
                    .map_err(|e| format!("cannot verify the local Docker network sandbox: {e}"))?,
            )
        {
            return Err(
                "Docker sandbox does not match the reported PID's network namespace".into(),
            );
        }
    }
    if client.inspect(target)? != before || !same_inode(&pinned, &fs::metadata(pid_ns)?) {
        return Err(
            "Docker target changed during discovery; retry with the current running container"
                .into(),
        );
    }
    Ok(namespace)
}

#[cfg(test)]
#[path = "../../tests/unit/adoption/docker.rs"]
mod tests;
