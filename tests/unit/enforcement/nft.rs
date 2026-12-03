use super::{LiveTable, require_elf, same_network, same_rule, trusted_executable};

#[test]
fn compares_kernel_address_spellings_and_retains_prefix_scope() {
    assert!(same_network("::c000:201/128", "::192.0.2.1"));
    assert!(same_network("192.0.2.1/32", "192.0.2.1"));
    assert!(!same_network("192.0.2.0/25", "192.0.2.0/24"));
    assert!(!same_network("accept", "drop"));
}

#[test]
fn rejects_an_nft_override_from_an_untrusted_directory() {
    let directory = std::env::temp_dir().join(format!(
        "netguard-untrusted-nft-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let executable = directory.join("nft");
    std::fs::write(&executable, b"#!/bin/sh\nexit 0\n").unwrap();

    let result = trusted_executable(&executable);
    std::fs::remove_file(&executable).unwrap();
    std::fs::remove_dir(&directory).unwrap();

    assert!(result.is_err());
}

#[test]
fn rejects_a_script_before_it_can_select_an_untrusted_interpreter() {
    let directory = std::env::temp_dir().join(format!(
        "netguard-nft-script-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&directory).unwrap();
    let executable = directory.join("nft");
    std::fs::write(&executable, b"#!/tmp/untrusted/interpreter\n").unwrap();

    let result = require_elf(&std::fs::File::open(&executable).unwrap());
    std::fs::remove_file(&executable).unwrap();
    std::fs::remove_dir(&directory).unwrap();

    assert!(result.unwrap_err().to_string().contains("ELF binary"));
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
