pub(crate) mod files;
pub(crate) mod inventory;
pub(crate) mod lsm_inventory;

use crate::Result;
use std::path::PathBuf;

pub(crate) const DEFAULT_DIR: &str = "/etc/netguard";

pub(crate) fn policy_dir() -> PathBuf {
    std::env::var_os("NETGUARD_POLICY_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| DEFAULT_DIR.into(), PathBuf::from)
}

pub(crate) fn named_path(name: &str, extension: &str) -> Result<PathBuf> {
    let bare = name.strip_suffix(&format!(".{extension}")).unwrap_or(name);
    if !crate::profile_name::is_valid(bare) {
        return Err("invalid profile name: use a letter or digit first, then letters, digits, dots, dashes or underscores".into());
    }
    Ok(policy_dir().join(format!("{bare}.{extension}")))
}

pub(crate) fn resolve(arg: &str) -> Result<String> {
    match arg.strip_prefix('@') {
        Some(name) => named_path(name, "policy")?
            .into_os_string()
            .into_string()
            .map_err(|_| "policy directory must be UTF-8".into()),
        None => Ok(arg.to_owned()),
    }
}

pub(crate) fn compile_runtime(reference: &str) -> Result<String> {
    let require_trusted = match std::env::var_os("NETGUARD_REQUIRE_TRUSTED_POLICY") {
        None => false,
        Some(value) if value == "0" => false,
        Some(value) if value == "1" => true,
        _ => return Err("NETGUARD_REQUIRE_TRUSTED_POLICY must be 0 or 1".into()),
    };
    if reference.starts_with('@') || require_trusted {
        files::compile_named(&resolve(reference)?)
    } else {
        crate::network_policy::compile(reference)
    }
}
