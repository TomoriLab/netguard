use super::Request;

#[test]
fn adoption_defaults_to_a_dry_run_on_a_named_policy() {
    let args = ["netns", "billing.prod", "--policy", "@billing.policy"].map(String::from);
    let request = Request::parse(&args).unwrap();
    assert_eq!(request.action, "check");
    assert_eq!(request.policy, "@billing.policy");
}

#[test]
fn ambiguous_actions_and_unsafe_selectors_are_rejected() {
    for tail in [
        vec!["netns", "../host", "--policy", "@billing"],
        vec!["netns", "billing", "--policy", "draft.policy"],
        vec!["netns", "billing", "--policy", "@/etc/profile"],
        vec!["netns", "billing", "--policy", "@a", "--apply", "--status"],
        vec!["netns", "billing", "--policy", "@a", "--docker-uid", "1000"],
        vec![
            "container",
            "billing",
            "--policy",
            "@a",
            "--docker-uid",
            "0",
        ],
        vec!["netns", "billing", "--policy", "@a", "--guard", "--check"],
        vec!["compose", "project", "web", "--apply"],
    ] {
        let args: Vec<_> = tail.into_iter().map(String::from).collect();
        assert!(Request::parse(&args).is_err(), "{args:?}");
    }
}
