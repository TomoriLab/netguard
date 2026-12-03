use crate::Result;
use std::fs;

pub(crate) fn run(args: &[String]) -> Result<()> {
    if args.len() > 1 {
        return Err("usage: netguard doctor [POLICY]".into());
    }
    println!("platform: linux/{}", std::env::consts::ARCH);
    println!(
        "systemd runtime directory present: {}",
        std::path::Path::new("/run/systemd/system").is_dir()
    );
    println!(
        "AppArmor kernel flag: {}",
        fs::read_to_string("/sys/module/apparmor/parameters/enabled")
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|_| "unavailable".into())
    );
    println!("SELinux global mode: {}", crate::selinux::diagnostic());
    println!(
        "kernel logging from other netns: {}",
        fs::read_to_string("/proc/sys/net/netfilter/nf_log_all_netns")
            .map(|s| s.trim().to_owned())
            .unwrap_or_else(|_| "not visible in this namespace".into())
    );
    let output = super::nft::command()?
        .arg("--version")
        .output()
        .map_err(|e| format!("nft executable unavailable: {e}"))?;
    if !output.status.success() {
        return Err("nft --version failed".into());
    }
    println!("{}", String::from_utf8_lossy(&output.stdout).trim());
    super::authority::require_authority()?;
    let rules = match args.first() {
        Some(path) => crate::network_policy::compile(path)?,
        None => crate::network_policy::compile_source(
            "doctor",
            "input default drop\noutput default drop\n",
        )?,
    };
    super::nft::transaction(&rules, super::nft::Operation::Check)?;
    println!("kernel policy dry-run passed");
    Ok(())
}
