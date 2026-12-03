use super::{Target, Unit, instance_config, property_paths};
use std::path::PathBuf;

#[test]
fn systemd_paths_preserve_quoted_spaces_and_escaped_characters() {
    assert_eq!(
        property_paths(r#"/usr/lib/systemd/system "/etc/a b/\$cost\"x.conf""#).unwrap(),
        [
            PathBuf::from("/usr/lib/systemd/system"),
            PathBuf::from("/etc/a b/$cost\"x.conf")
        ]
    );
    assert!(property_paths("").unwrap().is_empty());
}

#[test]
fn unexpected_path_encodings_fail_closed() {
    for list in [
        r#""/etc/unfinished"#,
        "relative",
        "/etc/a\n/b",
        r#""/etc/a\012b""#,
    ] {
        assert!(property_paths(list).is_err(), "{list:?}");
    }
}

fn inactive_instance() -> Unit {
    let name = Target::new("netns", "unit-test").unwrap();
    Unit {
        id: name.unit(),
        name,
        load: "loaded".into(),
        active: "inactive".into(),
        enabled: "disabled".into(),
        sub: "dead".into(),
        result: "success".into(),
        fragment: String::new(),
        job: String::new(),
        description: String::new(),
        start_timeout: String::new(),
        registered: true,
        drop_ins: String::new(),
        needs_reload: false,
    }
}

#[test]
fn removal_requires_a_disabled_idle_instance_without_a_queued_job() {
    let mut unit = inactive_instance();
    assert!(unit.require_removable().is_ok());
    unit.job = "123".into();
    assert!(unit.require_removable().is_err());
    unit.job.clear();
    for state in ["active", "activating", "deactivating", "failed"] {
        unit.active = state.into();
        assert!(unit.require_removable().is_err());
    }
    unit.active = "inactive".into();
    for state in ["enabled", "enabled-runtime", "masked", ""] {
        unit.enabled = state.into();
        assert!(unit.require_removable().is_err());
    }
}

#[test]
fn preflight_accepts_only_a_verified_drop_in_for_this_instance() {
    let mut unit = inactive_instance();
    assert!(!unit.has_external_drop_ins().unwrap());
    unit.drop_ins = instance_config::path(&unit.name).display().to_string();
    assert!(!unit.has_external_drop_ins().unwrap());
    unit.registered = false;
    assert!(unit.has_external_drop_ins().unwrap());
    unit.registered = true;
    unit.drop_ins
        .push_str(" /etc/systemd/system/service.d/90-local.conf");
    assert!(unit.has_external_drop_ins().unwrap());
}
