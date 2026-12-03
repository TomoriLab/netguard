use super::*;

#[test]
fn apparmor_accepts_literal_spaces_and_rejects_pattern_expansion() {
    for path in [
        "/etc/**",
        "/bin/../secrets",
        "/etc/\n/**",
        "/etc/{a,b}",
        "/",
    ] {
        assert!(literal_path(path).is_err());
    }
    let args = ["guard", "demo-edge", "/opt/edge one"].map(String::from);
    let output = render(&args).unwrap();
    assert!(output.contains("\"/opt/edge one/netguard\""));
    assert!(!output.contains("/run/netguard-native-demo"));
}
