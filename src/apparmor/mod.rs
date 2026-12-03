pub(crate) mod generate;
use crate::Result;
use std::fs;

pub fn require_profile(expected: &str) -> Result<()> {
    if !crate::profile_name::is_valid(expected) {
        return Err("invalid AppArmor profile name".into());
    }
    let label = fs::read_to_string("/proc/self/attr/apparmor/current")
        .or_else(|_| fs::read_to_string("/proc/self/attr/current"))
        .map_err(|e| format!("cannot read current AppArmor label: {e}"))?;
    if label.trim_matches(['\0', '\n']) != format!("{expected} (enforce)") {
        return Err(
            format!("required enforcing AppArmor profile '{expected}' is not attached").into(),
        );
    }
    Ok(())
}
