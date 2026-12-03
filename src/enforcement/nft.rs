use crate::Result;
use crate::network_policy::TABLE_NAME;
use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path};
use std::process::{Command, Stdio};

unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, argument: i32) -> i32;
}

const F_SETFD: i32 = 2;

fn require_elf(executable: &File) -> Result<()> {
    let mut signature = [0; 4];
    if executable.read_at(&mut signature, 0)? != signature.len() || signature != *b"\x7fELF" {
        return Err("nft executable must be an ELF binary".into());
    }
    Ok(())
}

fn trusted_executable(path: &Path) -> Result<File> {
    if !path.is_absolute() || path.components().any(|part| part == Component::ParentDir) {
        return Err("nft executable path must be absolute without parent components".into());
    }
    let resolved = fs::canonicalize(path)?;
    for directory in path.ancestors().skip(1).chain(resolved.ancestors().skip(1)) {
        let info = fs::metadata(directory)?;
        if !info.is_dir() || info.uid() != 0 || info.mode() & 0o022 != 0 {
            return Err(format!(
                "untrusted nft executable directory: {}",
                directory.display()
            )
            .into());
        }
    }
    let expected = fs::metadata(&resolved)?;
    if !expected.is_file() || expected.uid() != 0 || expected.mode() & 0o022 != 0 {
        return Err(format!("untrusted nft executable: {}", path.display()).into());
    }
    let executable = File::open(&resolved)?;
    let actual = executable.metadata()?;
    if actual.dev() != expected.dev() || actual.ino() != expected.ino() {
        return Err(format!("nft executable changed while opening: {}", path.display()).into());
    }
    require_elf(&executable)?;
    Ok(executable)
}

pub(super) fn command() -> Result<Command> {
    let path = if let Some(override_path) = env::var_os("NETGUARD_NFT") {
        let path = Path::new(&override_path);
        if !path.is_absolute() {
            return Err("NETGUARD_NFT must be an absolute executable path".into());
        }
        path.to_path_buf()
    } else {
        ["/usr/sbin/nft", "/usr/bin/nft", "/sbin/nft", "/bin/nft"]
            .into_iter()
            .map(Path::new)
            .find(|path| path.is_file())
            .ok_or("nft is unavailable in standard system paths; install nftables or set NETGUARD_NFT to its absolute path")?
            .to_path_buf()
    };
    let executable = trusted_executable(&path)?;
    let mut command = Command::new(format!("/proc/self/fd/{}", executable.as_raw_fd()));
    command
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

const LEGACY_TABLE_NAME: &str = "netguard_lab";

#[derive(Default)]
struct ManagedTables {
    current: bool,
    legacy: bool,
}

fn query(args: &[&str]) -> Result<Vec<u8>> {
    let output = command()?.args(args).output()?;
    if !output.status.success() {
        return Err(format!(
            "nft {} failed ({}): {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(output.stdout)
}

fn managed_tables() -> Result<ManagedTables> {
    let output = query(&["list", "tables", "inet"])?;
    let mut tables = ManagedTables::default();
    for line in output.split(|&byte| byte == b'\n') {
        match line.strip_prefix(b"table inet ") {
            Some(name) if name == TABLE_NAME.as_bytes() => tables.current = true,
            Some(name) if name == LEGACY_TABLE_NAME.as_bytes() => tables.legacy = true,
            _ => {}
        }
    }
    Ok(tables)
}

fn read_table(name: &str) -> Result<Vec<u8>> {
    query(&["--numeric-priority", "list", "table", "inet", name])
}

pub(super) fn transaction(rules: &str, check_only: bool) -> Result<()> {
    let migration = if managed_tables()?.legacy {
        // Adding before deleting also accepts a concurrent migration of the same table.
        format!("add table inet {LEGACY_TABLE_NAME}\ndelete table inet {LEGACY_TABLE_NAME}\n")
    } else {
        String::new()
    };
    let mut command = command()?;
    if check_only {
        command.arg("--check");
    }
    let mut child = command
        .args(["--file", "-"])
        .stdin(Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("missing nft stdin")?;
    let input = stdin
        .write_all(rules.as_bytes())
        .and_then(|()| stdin.write_all(migration.as_bytes()));
    drop(stdin);
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("nft transaction failed ({status})").into());
    }
    Ok(input?)
}

// nft prints full-width host prefixes without their suffix and drops indentation.
pub(super) fn matches_live(rules: &str) -> Result<bool> {
    let tables = managed_tables()?;
    if !tables.current || tables.legacy {
        return Ok(false);
    }
    let output = read_table(TABLE_NAME)?;
    let live = std::str::from_utf8(&output)?;
    let expected = rules.lines().skip(2).flat_map(str::split_whitespace);
    let mut actual = live.split_whitespace();
    for token in expected {
        let Some(live_token) = actual.next() else {
            return Ok(false);
        };
        if token != live_token && !same_network(token, live_token) {
            return Ok(false);
        }
    }
    Ok(actual.next().is_none())
}

fn same_network(expected: &str, live: &str) -> bool {
    // nft can print the same IPv6 address using a dotted IPv4 tail.
    fn parse(token: &str) -> Option<(std::net::IpAddr, u8)> {
        let (host, prefix) = token
            .split_once('/')
            .map_or((token, None), |(h, p)| (h, Some(p)));
        let address: std::net::IpAddr = host.parse().ok()?;
        let width = if address.is_ipv4() { 32 } else { 128 };
        let length = match prefix {
            Some(bits) => bits.parse().ok()?,
            None => width,
        };
        Some((address, length))
    }
    parse(expected).is_some_and(|network| Some(network) == parse(live))
}

pub(super) fn status(rules: &str) -> Result<()> {
    if !matches_live(rules)? {
        return Err("live table differs from the requested policy".into());
    }
    Ok(())
}

pub(crate) fn list() -> Result<()> {
    super::authority::require_authority()?;
    let tables = managed_tables()?;
    let mut stdout = io::stdout().lock();
    if tables.current {
        stdout.write_all(&read_table(TABLE_NAME)?)?;
    }
    if tables.legacy {
        stdout.write_all(&read_table(LEGACY_TABLE_NAME)?)?;
        eprintln!(
            "Legacy table inet {LEGACY_TABLE_NAME} is active. Stop the old guard and apply the policy or start the upgraded guard in this network namespace to migrate."
        );
    }
    if !tables.current && !tables.legacy {
        writeln!(stdout, "No NetGuard table in this network namespace.")?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/enforcement/nft.rs"]
mod tests;
