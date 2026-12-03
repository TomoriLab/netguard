use super::*;

const DEFAULTS: &str = "output default drop\ninput default drop\n";

#[test]
fn renders_direction_family_reply_handling_and_control_rules() {
    let source = format!(
        "{DEFAULTS}input allow tcp 192.0.2.0/24 443 # web\r\noutput allow udp 2001:db8::5 53\ninput allow loopback\noutput allow neighbor-discovery\n"
    );
    let result = compile_source("policy", &source).unwrap();
    assert!(result.contains("ip saddr 192.0.2.0/24 tcp dport 443 accept"));
    assert!(result.contains("ip6 daddr 2001:db8::5/128 udp dport 53 accept"));
    assert!(result.contains("iifname \"lo\" accept"));
    assert!(result.contains(
        "ip6 hoplimit 255 icmpv6 type { nd-neighbor-solicit, nd-neighbor-advert } accept"
    ));
    assert_eq!(
        result
            .matches("ct state established,related accept")
            .count(),
        2
    );
}

#[test]
fn drop_logging_is_opt_in_and_runs_after_allowed_traffic() {
    assert!(
        !compile_source("policy", DEFAULTS)
            .unwrap()
            .contains("log prefix")
    );
    let source = format!("input log-drops\n{DEFAULTS}output log-drops\noutput allow loopback");
    let result = compile_source("policy", &source).unwrap();
    assert!(
        result.contains(
            "limit rate 5/minute burst 10 packets log prefix \"[NETGUARD DROP IN] \"\n }\n"
        )
    );
    assert!(result.contains("oifname \"lo\" accept\n limit rate 5/minute burst 10 packets log prefix \"[NETGUARD DROP OUT] \"\n }\n"));
}

#[test]
fn rejects_duplicate_logging_and_logging_under_accept() {
    let duplicate = format!("{DEFAULTS}output log-drops\noutput log-drops");
    assert_eq!(
        compile_source("test", &duplicate).unwrap_err().to_string(),
        "test:4: duplicate output log-drops"
    );
    let conflicting = "input log-drops\ninput default accept\noutput default drop";
    assert_eq!(
        compile_source("test", conflicting).unwrap_err().to_string(),
        "test:1: 'input log-drops' requires 'input default drop'"
    );
}

#[test]
fn rejects_malformed_rules_before_rendering() {
    for (directive, diagnostic) in [
        ("input default accept", "duplicate input default"),
        ("input allow tcp 192.0.2.19/24 443", "host bits"),
        ("input allow tcp 192.0.2.0/33 443", "prefix length"),
        ("input allow tcp 2001:db8::/129 443", "prefix length"),
        ("input allow tcp ::ffff/0 443", "host bits"),
        ("output allow udp invalid 53", "IPv4 or IPv6"),
        ("output allow udp ::1 0", "1 to 65535"),
        ("input allow tcp 0.0.0.0/0 65536", "1 to 65535"),
        ("input allow tcp 0.0.0.0/0 443;drop", "1 to 65535"),
    ] {
        let source = format!("{DEFAULTS}{directive}");
        let error = compile_source("test.policy", &source)
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("test.policy:3:"), "{error}");
        assert!(error.contains(diagnostic), "{error}");
    }
}

#[test]
fn requires_explicit_defaults_and_accepts_aligned_boundary_networks() {
    assert!(
        compile_source("policy", "output default accept")
            .unwrap_err()
            .to_string()
            .contains("missing 'input default")
    );
    for network in [
        "0.0.0.0/0",
        "::/0",
        "192.0.2.2/31",
        "2001:db8::/127",
        "2001:db8::1/128",
    ] {
        let source = format!("{DEFAULTS}input allow tcp {network} 65535");
        compile_source("policy", &source).unwrap();
    }
}
