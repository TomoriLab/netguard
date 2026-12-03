use super::{LiveTable, same_network, same_rule};

#[test]
fn compares_kernel_address_spellings_and_retains_prefix_scope() {
    assert!(same_network("::c000:201/128", "::192.0.2.1"));
    assert!(same_network("192.0.2.1/32", "192.0.2.1"));
    assert!(!same_network("192.0.2.0/25", "192.0.2.0/24"));
    assert!(!same_network("accept", "drop"));
}

#[test]
fn recognizes_only_the_table_owner_comment_and_keeps_kernel_owner_information() {
    let owned = LiveTable::from_listing("netguard",
        "table inet netguard { # handle 27 progname nft\n\tflags owner\n\tcomment \"Managed by NetGuard v1\"\n}\n"
    ).unwrap();
    assert!(owned.marked);
    assert_eq!(owned.handle, 27);
    assert!(
        owned
            .listing
            .starts_with("table inet netguard { # progname nft\n")
    );

    let foreign = LiveTable::from_listing("netguard",
        "table inet netguard { # handle 42\n\tchain other { # handle 1\n\t\tcomment \"Managed by NetGuard v1\"\n\t}\n}\n"
    ).unwrap();
    assert!(!foreign.marked);
    assert!(LiveTable::from_listing("netguard", "table inet netguard {\n}\n").is_err());
}

#[test]
fn migration_compares_log_strings_exactly_and_normalizes_host_addresses() {
    assert!(!same_rule(
        r#"log prefix "[NETGUARD DROP IN] ""#,
        r#"log prefix "[NETGUARD  DROP IN] ""#
    ));
    assert!(same_rule(
        "ip6 daddr ::c000:201/128 tcp dport 80 accept",
        "ip6 daddr ::192.0.2.1 tcp dport 80 accept"
    ));
    assert!(!same_rule(
        "ip6 daddr ::c000:201/128 tcp dport 80 accept",
        "ip6 daddr ::192.0.2.1 tcp dport 81 accept"
    ));
}
