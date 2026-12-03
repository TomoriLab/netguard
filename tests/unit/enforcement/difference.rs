use super::write_changes;

fn changes(live: &[&str], desired: &[&str]) -> String {
    let mut out = Vec::new();
    write_changes(&mut out, live, desired).unwrap();
    String::from_utf8(out).unwrap()
}

#[test]
fn separates_changes_without_repeating_equivalent_rules() {
    let canonical = "ip daddr 192.0.2.1/32 udp dport 53 accept";
    let kernel = "ip daddr 192.0.2.1 udp dport 53 accept";
    let output = changes(
        &[
            "chain output {",
            "old",
            kernel,
            "present",
            "unexpected",
            "}",
        ],
        &["chain output {", "new", canonical, "present", "}"],
    );
    assert_eq!(
        output,
        "@@ live 2, policy 2 @@ chain output\n- old\n+ new\n@@ live 5, policy 5 @@ chain output\n- unexpected\n"
    );
}

#[test]
fn identifies_insertion_and_reordering_even_with_repeated_rules() {
    assert_eq!(
        changes(&["a", "b", "a"], &["a", "b", "b", "a"]),
        "@@ live 3, policy 3 @@\n+ b\n"
    );
    let reordered = changes(&["a", "b", "c"], &["b", "a", "c"]);
    assert!(reordered.contains("- a\n"));
    assert!(reordered.contains("+ a\n"));
}
