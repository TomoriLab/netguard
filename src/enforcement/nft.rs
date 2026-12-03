use crate::Result;
use std::env;
use std::io::Write;
use std::process::{Command, Stdio};

pub(super) fn command() -> Result<Command> {
    use std::path::Path;
    if let Some(override_path) = env::var_os("NETGUARD_NFT") {
        if !Path::new(&override_path).is_absolute() {
            return Err("NETGUARD_NFT must be an absolute executable path".into());
        }
        return Ok(Command::new(override_path));
    }
    for path in ["/usr/sbin/nft", "/usr/bin/nft", "/sbin/nft", "/bin/nft"] {
        if Path::new(path).is_file() {
            return Ok(Command::new(path));
        }
    }
    Err("nft is unavailable in standard system paths; install nftables or set NETGUARD_NFT to its absolute path".into())
}

pub(super) fn transaction(rules: &str, check_only: bool) -> Result<()> {
    let mut command = command()?;
    if check_only {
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
        .write_all(rules.as_bytes());
    let status = child.wait()?;
    if !status.success() {
        return Err(format!("nft transaction failed ({status})").into());
    }
    Ok(input?)
}

// nft prints full-width host prefixes without their suffix and drops indentation.
pub(super) fn matches_live(rules: &str) -> Result<bool> {
    let output = command()?
        .args([
            "--numeric-priority",
            "list",
            "table",
            "inet",
            "netguard_lab",
        ])
        .env("LC_ALL", "C")
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cannot inspect inet netguard_lab: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let live = std::str::from_utf8(&output.stdout)?;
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
    if !command()?
        .args([
            "--numeric-priority",
            "list",
            "table",
            "inet",
            "netguard_lab",
        ])
        .status()?
        .success()
    {
        return Err("cannot read the NetGuard table in this network namespace".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/enforcement/nft.rs"]
mod tests;
