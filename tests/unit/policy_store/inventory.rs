use super::*;
use std::os::unix::fs::symlink;

#[test]
fn validates_options_and_supports_dash_prefixed_paths() {
    let options = Options::parse(&["--json".into(), "--".into(), "-config".into()]).unwrap();
    assert!(options.json);
    assert_eq!(options.dir.as_deref(), Some(Path::new("-config")));
    assert!(Options::parse(&["--json".into(), "--json".into()]).is_err());
    assert!(Options::parse(&["one".into(), "two".into()]).is_err());
}

#[test]
fn lists_regular_files_and_links_in_name_order_and_reports_invalid_entries() {
    let dir = std::env::temp_dir().join(format!("netguard-catalog-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("b.policy"),
        "input default drop\noutput default drop\n",
    )
    .unwrap();
    fs::write(dir.join("bad.policy"), "invalid").unwrap();
    fs::write(dir.join("other.md"), "ignored").unwrap();
    symlink("b.policy", dir.join("a.policy")).unwrap();
    symlink("absent", dir.join("c.policy")).unwrap();
    fs::create_dir(dir.join("d.policy")).unwrap();
    let entries = inventory(&dir, false).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        ["a.policy", "b.policy", "bad.policy", "c.policy", "d.policy"]
    );
    assert!(entries[0].error.is_none() && entries[1].error.is_none());
    assert!(entries[2].error.as_ref().unwrap().contains(":1:"));
    assert!(entries[3].error.is_some() && entries[4].error.is_some());
    assert!(inventory(&dir, false).is_err());
}

#[test]
fn named_store_marks_links_invalid_while_custom_listings_stay_compatible() {
    let dir = std::env::temp_dir().join(format!("netguard-named-list-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("target.policy"),
        "input default drop\noutput default drop\n",
    )
    .unwrap();
    symlink("target.policy", dir.join("alias.policy")).unwrap();

    let custom = read_entries(&dir, false).unwrap();
    let named = read_entries(&dir, true).unwrap();
    fs::remove_dir_all(&dir).unwrap();

    let custom_alias = custom
        .iter()
        .find(|entry| entry.name == "alias.policy")
        .unwrap();
    assert!(custom_alias.error.is_none());
    let named_alias = named
        .iter()
        .find(|entry| entry.name == "alias.policy")
        .unwrap();
    assert!(named_alias.error.is_some());
}

#[test]
fn compatibility_inventory_includes_only_the_immediate_legacy_folder() {
    let dir = std::env::temp_dir().join(format!("netguard-legacy-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    assert!(inventory(&dir, true).unwrap().is_empty());
    let legacy = dir.join("policies.d");
    fs::create_dir_all(legacy.join("other")).unwrap();
    fs::create_dir(dir.join("unrelated")).unwrap();
    for relative in [
        "same.policy",
        "policies.d/same.policy",
        "policies.d/other/skip.policy",
        "unrelated/skip.policy",
    ] {
        fs::write(
            dir.join(relative),
            "input default drop\noutput default drop\n",
        )
        .unwrap();
    }
    let system = inventory(&dir, true).unwrap();
    let custom = inventory(&dir, false).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(custom.len(), 1);
    assert_eq!(system.len(), 2);
    assert!(
        system
            .iter()
            .all(|entry| entry.name == "same.policy" && entry.error.is_none())
    );
    assert_ne!(system[0].path, system[1].path);
}

#[test]
fn json_preserves_unicode_and_escapes_names_and_diagnostics() {
    let entries = [Entry {
        name: "x\".policy".into(),
        path: "a\\b".into(),
        error: Some("\u{e9}\n".into()),
    }];
    assert_eq!(
        render("p", &entries, true),
        "{\"directory\":\"p\",\"policies\":[{\"name\":\"x\\\".policy\",\"path\":\"a\\\\b\",\"valid\":false,\"error\":\"\u{e9}\\u000a\"}]}\n"
    );
    assert_eq!(
        render("p", &[], true),
        "{\"directory\":\"p\",\"policies\":[]}\n"
    );
    assert!(render("p", &[], false).contains("No .policy files"));
}
