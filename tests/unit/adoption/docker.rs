use super::*;

const ID: &str = "1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef";

fn row(mode: &str) -> String {
    format!("{ID}|42|running|2026-12-03T11:23:45.000Z|{mode}|/run/docker/netns/example")
}

#[test]
fn selectors_accept_engine_names_and_reject_invalid_arguments() {
    for name in ["api_1", "a12f", "Project.api-1"] {
        assert!(DockerTarget::Container(name).validate().is_ok());
    }
    for name in ["", "-host", "a/b", "a b", "a\nb", "a|b"] {
        assert!(DockerTarget::Container(name).validate().is_err());
    }
    assert!(
        DockerTarget::Compose {
            project: "prod-01",
            service: "api.v2"
        }
        .validate()
        .is_ok()
    );
    assert!(
        DockerTarget::Compose {
            project: "Prod.01",
            service: "app"
        }
        .validate()
        .is_err()
    );
}

#[test]
fn compose_requires_one_immutable_id_and_matching_labels() {
    assert_eq!(compose_id(&format!("{ID}\n")).unwrap(), ID);
    for ids in [
        "".into(),
        format!("{ID}\n{ID}\n"),
        "1234".into(),
        ID.to_ascii_uppercase(),
    ] {
        assert!(compose_id(&ids).is_err());
    }
    let target = DockerTarget::Compose {
        project: "prod",
        service: "api",
    };
    assert!(Container::parse(&format!("{}|prod|api|False\n", row("network-1")), &target).is_ok());
    for labels in [
        "",
        "|prod|other|False",
        "|other|api|False",
        "|prod|api",
        "|prod|api|",
        "|prod|api|True",
        "|prod|api|False|extra",
        "|prod|api\nother",
    ] {
        assert!(Container::parse(&format!("{}{labels}", row("bridge")), &target).is_err());
    }
}

#[test]
fn inspection_requires_live_separate_container_network_and_valid_identity() {
    let target = DockerTarget::Container("app");
    for mode in ["none", "bridge", "default", "custom"] {
        let item = Container::parse(&row(mode), &target).unwrap();
        assert_eq!(item.id, ID);
        assert_eq!(item.pid, 42);
    }
    for mode in ["", "host", "container:anchor", "service:anchor"] {
        assert!(Container::parse(&row(mode), &target).is_err());
    }
    for (from, to) in [
        (ID, "abc"),
        ("running", "paused"),
        ("|42|", "|1|"),
        ("|42|", "|4294967295|"),
    ] {
        assert!(Container::parse(&row("bridge").replace(from, to), &target).is_err());
    }
    let original = Container::parse(&row("bridge"), &target).unwrap();
    let replacement = Container::parse(&row("bridge").replace("000Z", "001Z"), &target).unwrap();
    assert_ne!(original, replacement);
}

#[test]
fn query_returns_after_stdout_closes_and_rejects_oversize_responses() {
    let mut echo = system_command::trusted(&["/usr/bin/printf", "/bin/printf"]).unwrap();
    assert_eq!(
        query(echo.arg("%s").arg("hello"), "fixture").unwrap(),
        "hello"
    );
    assert!(query(echo.arg("ignored"), "fixture").is_ok());
    let mut large = system_command::trusted(&["/usr/bin/printf", "/bin/printf"]).unwrap();
    assert!(
        query(large.arg("%20000s").arg(""), "fixture")
            .unwrap_err()
            .to_string()
            .contains("too large")
    );
}
