use super::*;
#[test]
fn address_and_port_are_validated_before_emitting_policy() {
    for peer in ["10.0.0.1/24", "10.0.0.1\ninput default accept", "999.0.0.1"] {
        let args = ["--ingress", "tcp", peer, "80"].map(String::from);
        assert!(render(&args).is_err());
    }
    let args = ["--egress", "udp", "2001:db8::1", "53"].map(String::from);
    assert!(
        render(&args)
            .unwrap()
            .contains("output allow udp 2001:db8::1 53")
    );
}
