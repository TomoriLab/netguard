use super::{LEGACY_TABLE_NAME, LiveTable, TABLE_NAME, managed_tables, policy_body, same_rule};
use crate::Result;
use std::io::Write;

pub(in crate::enforcement) fn report(
    rules: &str,
    path: &str,
    out: &mut impl Write,
) -> Result<bool> {
    let tables = managed_tables()?;
    let current = tables
        .current
        .then(|| LiveTable::read(TABLE_NAME))
        .transpose()?;
    if tables.legacy {
        writeln!(
            out,
            "Legacy table inet {LEGACY_TABLE_NAME} is present. Inspect it with netguard list --live."
        )?;
    }
    let Some(current) = current else {
        writeln!(out, "Missing live table inet {TABLE_NAME}.")?;
        writeln!(out, "+++ policy {path}")?;
        for line in rules.lines() {
            writeln!(out, "+ {}", line.trim())?;
        }
        return Ok(false);
    };
    if !current.marked {
        writeln!(
            out,
            "Live table inet {TABLE_NAME} has no NetGuard ownership marker. Inspect it with netguard list --live."
        )?;
        return Ok(false);
    }
    if current.matches_policy(rules) {
        writeln!(out, "inet {TABLE_NAME} matches {path}")?;
        return Ok(!tables.legacy);
    }

    writeln!(out, "--- live inet {TABLE_NAME}")?;
    writeln!(out, "+++ policy {path}")?;
    write_changes(
        out,
        &current.body().collect::<Vec<_>>(),
        &policy_body(rules).collect::<Vec<_>>(),
    )?;
    Ok(false)
}

// Limit the search for matching lines so large, unrelated rule sets take linear space and time.
const LOOKAHEAD: usize = 32;

fn next_edit(live: &[&str], desired: &[&str]) -> (usize, usize) {
    match (live.first(), desired.first()) {
        (Some(old), Some(new)) => {
            let remove = live[1..]
                .iter()
                .take(LOOKAHEAD)
                .position(|s| same_rule(new, s));
            let add = desired[1..]
                .iter()
                .take(LOOKAHEAD)
                .position(|s| same_rule(s, old));
            match (remove, add) {
                (Some(r), Some(a)) if r <= a => (r + 1, 0),
                (_, Some(a)) => (0, a + 1),
                (Some(r), None) => (r + 1, 0),
                (None, None) => (1, 1),
            }
        }
        (None, _) => (0, desired.len()),
        (_, None) => (live.len(), 0),
    }
}

fn write_changes(out: &mut impl Write, live: &[&str], desired: &[&str]) -> std::io::Result<()> {
    let prefix = desired
        .iter()
        .zip(live)
        .take_while(|(a, b)| same_rule(a, b))
        .count();
    let suffix = desired[prefix..]
        .iter()
        .rev()
        .zip(live[prefix..].iter().rev())
        .take_while(|(a, b)| same_rule(a, b))
        .count();
    let live = &live[..live.len() - suffix];
    let desired = &desired[..desired.len() - suffix];
    let (mut live_offset, mut desired_offset) = (prefix, prefix);
    let mut chain = desired[..prefix]
        .iter()
        .rev()
        .find(|s| s.starts_with("chain "))
        .map_or("", |line| line.trim_end_matches(" {"));
    let mut in_hunk = false;
    while live_offset < live.len() || desired_offset < desired.len() {
        if let Some(new) = desired.get(desired_offset).filter(|line| {
            live.get(live_offset)
                .is_some_and(|old| same_rule(line, old))
        }) {
            if new.starts_with("chain ") {
                chain = new.trim_end_matches(" {");
            }
            live_offset += 1;
            desired_offset += 1;
            in_hunk = false;
            continue;
        }
        if !in_hunk {
            write!(
                out,
                "@@ live {}, policy {} @@",
                live_offset + 1,
                desired_offset + 1
            )?;
            if !chain.is_empty() {
                write!(out, " {chain}")?;
            }
            writeln!(out)?;
            in_hunk = true;
        }
        let (removed, added) = next_edit(&live[live_offset..], &desired[desired_offset..]);
        for rule in &live[live_offset..live_offset + removed] {
            writeln!(out, "- {rule}")?;
        }
        for rule in &desired[desired_offset..desired_offset + added] {
            writeln!(out, "+ {rule}")?;
            if rule.starts_with("chain ") {
                chain = rule.trim_end_matches(" {");
            }
        }
        live_offset += removed;
        desired_offset += added;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/unit/enforcement/difference.rs"]
mod tests;
