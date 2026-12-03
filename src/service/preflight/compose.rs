use super::{Check, State, at, manager, open_config, unknown};
use crate::{Result, service::Target, trusted_path};
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};

const DEFAULT_PROJECT: &str = "/opt/netguard";
const MAX_ENV_BYTES: u64 = 64 * 1024;

pub(super) fn parse_project_dir(source: &str) -> Result<PathBuf> {
    let unsupported = || {
        unknown(
            "instance environment uses syntax outside the preflight parser; inspect NETGUARD_PROJECT_DIR",
        )
    };
    if source.chars().any(|c| {
        matches!(c, '\0' | '\u{feff}' | '\u{fdd0}'..='\u{fdef}') || c as u32 & 0xffff >= 0xfffe
    }) {
        return Err(unsupported());
    }
    let mut project = PathBuf::from(DEFAULT_PROJECT);
    for raw in source.lines() {
        let line = raw.trim_matches([' ', '\t']);
        if line.ends_with('\\') {
            return Err(unsupported());
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        // Reject continuations and multiline quotes even in other variables: they can absorb the next assignment.
        let (key, value) = line.split_once('=').ok_or_else(unsupported)?;
        if key.is_empty()
            || key.as_bytes()[0].is_ascii_digit()
            || !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || value.contains('\\')
            || value.chars().any(|c| c.is_control() && c != '\t')
        {
            return Err(unsupported());
        }
        let value = value.trim_matches([' ', '\t']);
        let value = match value.chars().next() {
            Some(q @ ('\'' | '"')) => value[1..]
                .strip_suffix(q)
                .filter(|s| !s.contains(q))
                .ok_or_else(unsupported)?,
            _ if value.contains(['\'', '"']) => return Err(unsupported()),
            _ => value,
        };
        if key == "NETGUARD_PROJECT_DIR" {
            if !Path::new(value).is_absolute() || value.chars().any(char::is_control) {
                return Err(unsupported());
            }
            project = PathBuf::from(value);
        }
    }
    Ok(project)
}

fn project_dir(instance_file: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(instance_file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(DEFAULT_PROJECT.into()),
        result => {
            result?;
        }
    }
    let mut file = open_config(instance_file)?.take(MAX_ENV_BYTES + 1);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ENV_BYTES {
        return Err(unknown(
            "instance environment exceeds the 64 KiB preflight limit",
        ));
    }
    let source =
        std::str::from_utf8(&bytes).map_err(|_| unknown("instance environment is not UTF-8"))?;
    parse_project_dir(source)
}

fn compose_file(path: &Path) -> Result<String> {
    trusted_path::check(path, "Compose deployment path")?;
    if !fs::metadata(path)?.is_file() {
        return Err(format!("expected a regular Compose file at {}", path.display()).into());
    }
    Ok(format!("{} exists under trusted ownership", path.display()))
}

fn executable(path: &Path) -> Result<String> {
    trusted_path::check(path, "Docker executable")?;
    let info = fs::metadata(path)?;
    if !info.is_file() || info.permissions().mode() & 0o111 == 0 {
        return Err(format!("{} is not executable", path.display()).into());
    }
    Ok(format!("{} is executable", path.display()))
}

fn compose_plugin() -> Result<String> {
    // Match Docker's system plugin search order. User and custom plugin directories are outside this inspection.
    for directory in [
        "/usr/local/lib/docker/cli-plugins",
        "/usr/local/libexec/docker/cli-plugins",
        "/usr/lib/docker/cli-plugins",
        "/usr/libexec/docker/cli-plugins",
    ] {
        let path = Path::new(directory).join("docker-compose");
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            result => {
                result?;
            }
        }
        return at(&path, executable);
    }
    Err(unknown(
        "no docker-compose executable found in Docker's system plugin directories; check the service's Docker CLI configuration",
    ))
}

fn docker_socket(path: &Path) -> Result<String> {
    let info = match fs::metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return Err(unknown(
                "socket currently absent; systemd may create it when starting docker.service",
            ));
        }
        result => result?,
    };
    if !info.file_type().is_socket() {
        return Err(format!("{} is not a Unix socket", path.display()).into());
    }
    Ok(format!("{} is a Unix socket", path.display()))
}

pub(super) fn examine(target: &Target, checks: &mut Vec<Check>) {
    let docker_unit = match manager::docker_load_state() {
        Ok(state) if state == "loaded" => {
            Check::new("docker-service", State::Pass, "docker.service is loaded")
        }
        Ok(state) => Check::new(
            "docker-service",
            State::Fail,
            format!("docker.service load state is {state}"),
        ),
        Err(error) => Check::new("docker-service", State::Unknown, error.to_string()),
    };
    checks.push(docker_unit);
    checks.push(Check::probe("compose-plugin", compose_plugin()));
    checks.push(Check::probe(
        "docker-cli",
        at(Path::new("/usr/bin/docker"), executable),
    ));
    checks.push(Check::probe(
        "docker-socket",
        at(Path::new("/run/docker.sock"), docker_socket),
    ));
    let instance_file = Path::new("/etc/netguard/instances").join(format!("{}.env", target.name));
    match project_dir(&instance_file) {
        Ok(project) => {
            for (id, name) in [
                ("compose-file", "compose.yaml"),
                ("compose-release-file", "compose.release.yaml"),
            ] {
                checks.push(Check::probe(id, at(&project.join(name), compose_file)));
            }
        }
        Err(error) => {
            let mut check = Check::probe("project-directory", Err(error));
            check.detail = format!("{}: {}", instance_file.display(), check.detail);
            checks.push(check);
        }
    }
}
