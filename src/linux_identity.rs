pub(crate) fn host_root(status: &str, mapping: &str) -> bool {
    let mut maps = mapping.lines().filter(|line| !line.trim().is_empty());
    let full_map = maps
        .next()
        .is_some_and(|line| line.split_whitespace().eq(["0", "0", "4294967295"]))
        && maps.next().is_none();
    let effective_uid = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1));
    full_map && effective_uid == Some("0")
}

#[cfg(test)]
#[path = "../tests/unit/enforcement/host_identity.rs"]
mod tests;
