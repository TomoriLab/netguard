use super::*;

fn parse(args: &[&str]) -> Result<Options> {
    Options::parse(
        &args
            .iter()
            .map(|arg| String::from(*arg))
            .collect::<Vec<_>>(),
    )
}

#[test]
fn recognizes_kernel_facility_exact_prefix_direction_and_boot_timestamp() {
    let record = b"4,25,12345678,-,extended;[NETGUARD DROP OUT] IN= OUT=eth0\n DEVICE=n1\n";
    let expected = "[12.345678] [NETGUARD DROP OUT] IN= OUT=eth0";
    assert_eq!(packet(record, None).as_deref(), Some(expected));
    assert_eq!(
        packet(record, Some(Direction::Out)).as_deref(),
        Some(expected)
    );
    assert!(packet(record, Some(Direction::In)).is_none());

    for other in [
        "12,25,1,-;[NETGUARD DROP IN] IN=lo",
        "4,25,1,-;process: [NETGUARD DROP IN] IN=lo",
        "4,25,1,-;[NETGUARD DROP INBOUND] IN=lo",
        "4,25,1,-;other\n [NETGUARD DROP IN] IN=lo",
        "invalid",
    ] {
        assert!(packet(other.as_bytes(), None).is_none(), "{other}");
    }
    assert!(packet(b"6,9,10,-;[NETGUARD DROP IN] IN=lo", Some(Direction::In)).is_some());
}

#[test]
fn accepts_bounded_history_and_rejects_invalid_or_duplicate_options() {
    assert_eq!(parse(&[]).unwrap().lines, DEFAULT_LINES);
    assert_eq!(parse(&["--lines", "1000"]).unwrap().lines, MAX_LINES);
    let opts = parse(&["--follow", "--lines", "0", "--direction", "in"]).unwrap();
    assert!(opts.follow);
    assert_eq!(opts.lines, 0);
    assert_eq!(opts.direction, Some(Direction::In));
    for bad in [
        &["--lines", "1001"][..],
        &["--lines", "-1"],
        &["--lines", "5", "--lines", "1"],
        &["--follow", "--follow"],
        &["--direction", "egress"],
        &["--direction", "in", "--direction", "out"],
        &["--direction"],
        &["--invalid"],
    ] {
        assert!(parse(bad).is_err(), "{bad:?}");
    }
}
