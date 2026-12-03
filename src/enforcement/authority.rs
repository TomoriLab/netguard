use crate::{Result, linux_identity::host_root};
use std::{env, fs};

pub fn require_authority() -> Result<()> {
    let status = fs::read_to_string("/proc/self/status")?;
    if !host_root(&status, &fs::read_to_string("/proc/self/uid_map")?) {
        return Err("live policy operations require host root (effective UID 0 and a full identity UID map); run the enforcer outside rootless Docker".into());
    }
    let caps = status
        .lines()
        .find_map(|line| line.strip_prefix("CapEff:"))
        .and_then(|bits| u64::from_str_radix(bits.trim(), 16).ok())
        .unwrap_or(0);
    if caps & (1 << 12) == 0 {
        return Err("live policy operations require CAP_NET_ADMIN".into());
    }
    if let Some(profile) = env::var_os("NETGUARD_REQUIRE_APPARMOR") {
        crate::apparmor::require_profile(
            profile.to_str().ok_or("non-UTF-8 AppArmor profile name")?,
        )?;
    }
    if let Some(kind) = env::var_os("NETGUARD_REQUIRE_SELINUX_TYPE") {
        crate::selinux::require_type(kind.to_str().ok_or("non-UTF-8 SELinux type name")?)?;
    }
    Ok(())
}
