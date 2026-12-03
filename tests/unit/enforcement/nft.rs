use super::same_network;
#[test]
fn compares_kernel_address_spellings_and_retains_prefix_scope() {
    assert!(same_network("::c000:201/128", "::192.0.2.1"));
    assert!(same_network("192.0.2.1/32", "192.0.2.1"));
    assert!(!same_network("192.0.2.0/25", "192.0.2.0/24"));
    assert!(!same_network("accept", "drop"));
}
