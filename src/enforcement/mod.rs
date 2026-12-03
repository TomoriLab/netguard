mod authority;
pub(crate) use authority::require_authority;
pub(crate) mod doctor;
pub(crate) mod nft;

use crate::Result;
use crate::network_policy::TABLE_NAME;
use nft::{Operation, matches_live, status, transaction};
use std::{env, thread, time::Duration};

pub(crate) fn notify_ready() -> Result<()> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram};

    let Some(destination) = env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    let address = if let Some(name) = destination.as_bytes().strip_prefix(b"@") {
        SocketAddr::from_abstract_name(name)?
    } else {
        SocketAddr::from_pathname(destination)?
    };
    UnixDatagram::unbound()?.send_to_addr(
        b"READY=1\nSTATUS=NetGuard policy applied and verified",
        &address,
    )?;
    Ok(())
}

pub(crate) fn reconcile(path: &str, last_good: Option<&str>) -> Result<String> {
    let candidate = crate::policy_store::compile_runtime(path);
    let Some(desired) = candidate.as_deref().ok().or(last_good) else {
        return candidate;
    };
    if !matches_live(desired).unwrap_or(false) {
        transaction(desired, Operation::Apply)?;
        status(desired)?;
        eprintln!("Reconciled inet {TABLE_NAME}");
    }
    candidate
}

fn guard(path: &str, mut last_good: String) -> Result<()> {
    transaction(&last_good, Operation::Apply)?;
    status(&last_good)?;
    notify_ready()?;
    eprintln!("NetGuard ready: {path}");
    let mut previous_error = String::new();
    loop {
        thread::sleep(Duration::from_secs(2));
        let result = reconcile(path, Some(&last_good)).map(|rules| last_good = rules);
        let diagnostic = result.err().map(|e| e.to_string()).unwrap_or_default();
        if diagnostic != previous_error {
            if diagnostic.is_empty() {
                eprintln!("Policy healthy: {path}");
            } else {
                eprintln!("Policy reconciliation error: {diagnostic}");
            }
            previous_error = diagnostic;
        }
    }
}

pub(crate) fn diff(path: &str) -> Result<bool> {
    require_authority()?;
    let rules = crate::policy_store::compile_runtime(path)?;
    nft::report(&rules, path, &mut std::io::stdout().lock())
}

pub(crate) fn execute(action: &str, path: &str) -> Result<()> {
    require_authority()?;
    let rules = crate::policy_store::compile_runtime(path)?;
    match action {
        "check" => transaction(&rules, Operation::Check),
        "apply" => transaction(&rules, Operation::Apply),
        "migrate" => transaction(&rules, Operation::Migrate),
        "status" => {
            status(&rules)?;
            println!("in sync: {path}");
            Ok(())
        }
        "guard" => guard(path, rules),
        _ => Err(format!("unknown enforcement operation: {action}").into()),
    }
}
