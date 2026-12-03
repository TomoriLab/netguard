use super::*;

#[test]
fn discovers_the_kernel_flag_on_full_and_file_mounts() {
    let full = "42 2 0:12 / /sys/fs/selinux rw shared:3 - selinuxfs selinuxfs rw";
    let bind = r"43 2 0:12 /enforce /run/selinux\040flag ro - selinuxfs selinuxfs rw";
    assert_eq!(
        enforce_mount(full),
        Some(("42", "/sys/fs/selinux/enforce".into()))
    );
    assert_eq!(
        enforce_mount(bind),
        Some(("43", "/run/selinux flag".into()))
    );
    assert!(enforce_mount(&bind.replace("selinuxfs", "tmpfs")).is_none());
    assert!(enforce_mount(&bind.replace("/enforce", "/deny_unknown")).is_none());
}

#[test]
fn parses_kernel_state_without_treating_unknown_values_as_enforcing() {
    assert_eq!(mode(b"1").unwrap(), "enforcing");
    assert_eq!(mode(b"0\n").unwrap(), "permissive");
    for invalid in [b"".as_slice(), b"enforcing", b"10", b"1\0"] {
        assert!(mode(invalid).is_err());
    }
}

#[test]
fn extracts_the_type_with_or_without_mls_categories() {
    assert_eq!(
        context_type("system_u:system_r:guard_t").unwrap(),
        "guard_t"
    );
    assert_eq!(
        context_type("system_u:system_r:guard_t:s0:c3,c24\0").unwrap(),
        "guard_t"
    );
    for other in [
        "unconfined",
        "guard_t (enforce)",
        "user:role:guard_t:",
        ":role:guard_t",
        "user::guard_t",
        "user:role:guard_t (enforce)",
        "user:role:guard_t:s0\nx",
    ] {
        assert!(context_type(other).is_err());
    }
    for invalid in ["", "1guard_t", "user:role:guard_t", "guard_t\n", "guard_t*"] {
        assert!(!valid_type(invalid));
    }
}
