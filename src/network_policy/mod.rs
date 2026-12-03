pub(crate) mod generate;

use std::error::Error;
use std::fmt::Write;
use std::net::IpAddr;

pub(crate) const TABLE_NAME: &str = "netguard";
pub(crate) const TABLE_MARKER: &str = r#"comment "Managed by NetGuard v1""#;

#[derive(Default)]
struct Chain {
    default: Option<&'static str>,
    rules: Vec<String>,
    log_drops_line: Option<usize>,
}

fn network(token: &str) -> Result<(IpAddr, u8), String> {
    let (host, prefix) = token
        .split_once('/')
        .map_or((token, None), |(host, prefix)| (host, Some(prefix)));
    let address: IpAddr = host
        .parse()
        .map_err(|_| format!("expected an IPv4 or IPv6 address, found '{host}'"))?;
    let (width, value): (u8, u128) = match address {
        IpAddr::V4(ip) => (32, u32::from(ip).into()),
        IpAddr::V6(ip) => (128, u128::from(ip)),
    };
    let bits = match prefix {
        None => width,
        Some(text) => text
            .parse::<u8>()
            .ok()
            .filter(|bits| *bits <= width)
            .ok_or_else(|| format!("expected a prefix length from 0 to {width} in '{token}'"))?,
    };
    let mask = u128::MAX.checked_shl((width - bits).into()).unwrap_or(0);
    if value & !mask != 0 {
        return Err(format!(
            "CIDR '{token}' has host bits set; specify a network address or a single host"
        ));
    }
    Ok((address, bits))
}

fn add_directive(
    chains: &mut [Chain; 2],
    words: &[&str],
    line_number: usize,
) -> Result<(), String> {
    let (index, field) = match words[0] {
        "input" => (0, "saddr"),
        "output" => (1, "daddr"),
        _ => return Err("expected 'input' or 'output'".into()),
    };
    let chain = &mut chains[index];
    match &words[1..] {
        ["default", verdict] => {
            let policy = match *verdict {
                "drop" => "drop",
                "accept" => "accept",
                _ => return Err("expected a default of 'drop' or 'accept'".into()),
            };
            if chain.default.replace(policy).is_some() {
                return Err(format!("duplicate {} default", words[0]));
            }
        }
        ["log-drops"] => {
            if chain.log_drops_line.replace(line_number).is_some() {
                return Err(format!("duplicate {} log-drops", words[0]));
            }
        }
        ["allow", "neighbor-discovery"] => {
            chain.rules.push("ip6 hoplimit 255 icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert } accept".into());
        }
        ["allow", "loopback"] => {
            let interface = if index == 0 { "iifname" } else { "oifname" };
            chain.rules.push(format!("{interface} \"lo\" accept"));
        }
        ["allow", protocol @ ("tcp" | "udp"), peer, port] => {
            let (address, prefix) = network(peer)?;
            let port = port.parse::<std::num::NonZeroU16>()
                .map_err(|_| "expected a TCP or UDP port from 1 to 65535")?;
            let family = if address.is_ipv4() { "ip" } else { "ip6" };
            chain.rules.push(format!("{family} {field} {address}/{prefix} {protocol} dport {port} accept"));
        }
        _ => return Err("expected 'default drop|accept', 'allow tcp|udp ADDRESS[/PREFIX] PORT', 'allow loopback', 'allow neighbor-discovery' or 'log-drops'".into()),
    }
    Ok(())
}

pub(crate) fn compile_source(path: &str, source: &str) -> Result<String, Box<dyn Error>> {
    let mut chains = [Chain::default(), Chain::default()];
    for (index, line) in source.lines().enumerate() {
        let words: Vec<_> = line
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .collect();
        if !words.is_empty() {
            add_directive(&mut chains, &words, index + 1)
                .map_err(|message| format!("{path}:{}: {message}", index + 1))?;
        }
    }
    let mut output = format!("create table inet {TABLE_NAME} {{\n {TABLE_MARKER}\n");
    for (name, chain) in ["input", "output"].into_iter().zip(chains) {
        let default = chain
            .default
            .ok_or_else(|| format!("{path}: missing '{name} default drop|accept'"))?;
        writeln!(
            output,
            " chain {name} {{\n type filter hook {name} priority -150; policy {default};\n ct state established,related accept"
        )?;
        for rule in chain.rules {
            writeln!(output, " {rule}")?;
        }
        if let Some(line) = chain.log_drops_line {
            if default != "drop" {
                return Err(format!(
                    "{path}:{line}: '{name} log-drops' requires '{name} default drop'"
                )
                .into());
            }
            let direction = if name == "input" { "IN" } else { "OUT" };
            // nft uses warning priority by default and omits it when listing rules.
            // The chain policy drops every unmatched packet regardless of the logging limit.
            writeln!(
                output,
                " limit rate 5/minute burst 10 packets log prefix \"[NETGUARD DROP {direction}] \""
            )?;
        }
        output.push_str(" }\n");
    }
    output.push_str("}\n");
    Ok(output)
}

pub fn compile(path: &str) -> Result<String, Box<dyn Error>> {
    let source = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    compile_source(path, &source)
}

#[cfg(test)]
#[path = "../../tests/unit/network_policy/compiler.rs"]
mod tests;
