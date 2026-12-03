use super::Target;

#[test]
fn instance_names_round_trip_without_normalization() {
    for (kind, name, unit) in [
        ("netns", "API.policy", "netguard@API.policy.service"),
        (
            "compose",
            "prod_2-blue",
            "netguard-compose@prod_2-blue.service",
        ),
    ] {
        let target = Target::new(kind, name).unwrap();
        assert_eq!(target.unit(), unit);
        assert_eq!(Target::from_unit(unit), Some(target));
    }
}

#[test]
fn accepts_only_supported_instance_names_and_templates() {
    for name in ["", "-arg", "/tmp/x", "a@b", "..", "*", "a b", "a\\x20b"] {
        assert!(Target::new("netns", name).is_err());
    }
    assert!(Target::new("netns", &"a".repeat(128)).is_ok());
    assert!(Target::new("netns", &"a".repeat(129)).is_err());
    assert!(Target::new("compose", "Prod").is_err());
    assert!(Target::new("compose", "prod.foo").is_err());
    assert!(Target::new("other", "api").is_err());
    for unit in [
        "netguard@.service",
        "ssh@api.service",
        "netguard@api.socket",
        "netguard@api@a.service",
    ] {
        assert!(Target::from_unit(unit).is_none());
    }
}
