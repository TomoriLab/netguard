use crate::Result;
use crate::network_policy::{TABLE_MARKER, TABLE_NAME};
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

struct LiveTable {
    handle: u64,
    listing: String,
    marked: bool,
}

impl LiveTable {
    fn read(name: &str) -> Result<Self> {
        let bytes = query(&[
            "--handle",
            "--numeric-priority",
            "list",
            "table",
            "inet",
            name,
        ])?;
        Self::from_listing(name, std::str::from_utf8(&bytes)?)
    }

    fn from_listing(name: &str, text: &str) -> Result<Self> {
        let mut lines = text.lines();
        let prefix = format!("table inet {name} {{ # handle ");
        let header = lines
            .next()
            .and_then(|line| line.strip_prefix(&prefix))
            .ok_or("nft did not report the requested table handle")?;
        // Kernel-owned tables also report the process name after the numeric handle.
        let (number, owner) = header.split_once(" progname ").unwrap_or((header, ""));
        let handle = number.parse().map_err(|_| "invalid nft table handle")?;
        let mut listing = format!("table inet {name} {{");
        if !owner.is_empty() {
            listing.push_str(" # progname ");
            listing.push_str(owner);
        }
        listing.push('\n');
        for line in lines {
            // nft appends handles to declarations and rules, outside quoted strings.
            let rule = line
                .rsplit_once(" # handle ")
                .filter(|(_, suffix)| suffix.parse::<u64>().is_ok())
                .map_or(line, |(rule, _)| rule);
            listing.push_str(rule);
            listing.push('\n');
        }
        let mut properties = listing.lines().skip(1);
        let mut first = properties.next();
        if first.is_some_and(|line| line.starts_with("\tflags ")) {
            first = properties.next();
        }
        let marked = first.and_then(|line| line.strip_prefix('\t')) == Some(TABLE_MARKER);
        Ok(Self {
            handle,
            listing,
            marked,
        })
    }

    fn matches_policy(&self, rules: &str) -> bool {
        // Compare the complete table body apart from the compiler's header and owner comment.
        let expected = rules
            .lines()
            .skip(2)
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let mut actual = self
            .listing
            .lines()
            .skip(1)
            .filter(|line| !(self.marked && line.strip_prefix('\t') == Some(TABLE_MARKER)))
            .map(str::trim)
            .filter(|line| !line.is_empty());
        for line in expected {
            if !actual.next().is_some_and(|live| same_rule(line, live)) {
                return false;
            }
        }
        actual.next().is_none()
    }
}

fn same_rule(expected: &str, live: &str) -> bool {
    if expected == live {
        return true;
    }
    // Only an address operand can change spelling. Preserve quoted strings and all other tokens.
    for prefix in ["ip saddr ", "ip daddr ", "ip6 saddr ", "ip6 daddr "] {
        if let (Some((address, rest)), Some((live_address, live_rest))) = (
            expected
                .strip_prefix(prefix)
                .and_then(|rule| rule.split_once(' ')),
            live.strip_prefix(prefix)
                .and_then(|rule| rule.split_once(' ')),
        ) {
            return rest == live_rest && same_network(address, live_address);
        }
    }
    false
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Operation {
    Check,
    Apply,
    Migrate,
}

pub(super) fn transaction(rules: &str, operation: Operation) -> Result<()> {
    let tables = managed_tables()?;
    if operation == Operation::Migrate && !tables.current && !tables.legacy {
        return Err("no NetGuard table to migrate in this network namespace".into());
    }
    let mut batch = String::new();
    if tables.current {
        let current = LiveTable::read(TABLE_NAME)?;
        if !current.marked && operation != Operation::Migrate {
            return Err("inet netguard has no NetGuard ownership marker; inspect the table and use migrate POLICY only for a matching NetGuard deployment".into());
        }
        if operation == Operation::Migrate {
            if !current.matches_policy(rules) {
                return Err(
                    "inet netguard differs from the supplied policy; migration refused".into(),
                );
            }
            if current.marked && !tables.legacy {
                return Ok(());
            }
        }
        batch.push_str(&format!("delete table inet handle {}\n", current.handle));
    }
    batch.push_str(rules);
    if tables.legacy {
        let legacy = LiveTable::read(LEGACY_TABLE_NAME)?;
        if legacy.marked || !legacy.matches_policy(rules) {
            return Err("inet netguard_lab differs from the expected legacy policy; migrate with the currently deployed policy before applying changes".into());
        }
        batch.push_str(&format!("delete table inet handle {}\n", legacy.handle));
    }

    let mut command = command()?;
    if operation == Operation::Check {
        command.arg("--check");
    }
    let mut child = command
        .args(["--file", "-"])
        .stdin(Stdio::piped())
        .spawn()?;
    let input = child
        .stdin
        .take()
        .ok_or("missing nft stdin")?
        .write_all(batch.as_bytes());
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("nft transaction failed ({status})").into());
    }
    Ok(input?)
}

pub(super) fn matches_live(rules: &str) -> Result<bool> {
    let tables = managed_tables()?;
    if !tables.current || tables.legacy {
        return Ok(false);
    }
    let current = LiveTable::read(TABLE_NAME)?;
    Ok(current.marked && current.matches_policy(rules))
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
        let current = LiveTable::read(TABLE_NAME)?;
        stdout.write_all(current.listing.as_bytes())?;
        if !current.marked {
            eprintln!("inet netguard has no NetGuard ownership marker.");
        }
    }
    if tables.legacy {
        stdout.write_all(LiveTable::read(LEGACY_TABLE_NAME)?.listing.as_bytes())?;
        eprintln!(
            "Legacy table inet {LEGACY_TABLE_NAME} is active. Stop other writers and run migrate POLICY with the currently deployed policy in this network namespace."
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
