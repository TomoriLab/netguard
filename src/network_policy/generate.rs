use crate::Result;
use std::fmt::Write;

pub(crate) fn render(mut args: &[String]) -> Result<String> {
    let mut text = String::from("input default drop\noutput default drop\n");
    let mut logging = true;
    while let Some((option, rest)) = args.split_first() {
        match option.as_str() {
            "--ingress" | "--egress" => {
                let [protocol, address, port, tail @ ..] = rest else {
                    return Err(format!("{option} requires PROTOCOL ADDRESS PORT (for example: --egress tcp 192.0.2.8 443)").into());
                };
                if !matches!(protocol.as_str(), "tcp" | "udp")
                    || !address
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() || ".:/".contains(c))
                    || !port.bytes().all(|c| c.is_ascii_digit())
                {
                    return Err("expected tcp|udp, numeric IP or CIDR and numeric port".into());
                }
                let direction = if option == "--ingress" {
                    "input"
                } else {
                    "output"
                };
                writeln!(text, "{direction} allow {protocol} {address} {port}")?;
                args = tail;
                continue;
            }
            "--loopback" => text.push_str("input allow loopback\noutput allow loopback\n"),
            "--neighbor-discovery" => {
                text.push_str("input allow neighbor-discovery\noutput allow neighbor-discovery\n")
            }
            "--no-log" => logging = false,
            _ => {
                return Err(format!(
                    "unknown network option {option:?}. Run 'netguard help generate network'."
                )
                .into());
            }
        }
        args = rest;
    }
    if logging {
        text.push_str("input log-drops\noutput log-drops\n");
    }
    super::compile_source("<generated>", &text)?;
    Ok(text)
}

#[cfg(test)]
#[path = "../../tests/unit/network_policy/generation.rs"]
mod tests;
