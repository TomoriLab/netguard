mod authority;
pub(crate) mod doctor;
pub(crate) mod nft;

use crate::Result;
use crate::network_policy::TABLE_NAME;
use nft::{matches_live, status, transaction};
use std::{env, thread, time::Duration};

fn notify_ready() -> Result<()> {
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

fn guard(path: &str, mut last_good: String) -> Result<()> {
    transaction(&last_good, false)?;
    status(&last_good)?;
    notify_ready()?;
    eprintln!("NetGuard ready: {path}");
    let mut previous_error = String::new();
    loop {
        thread::sleep(Duration::from_secs(2));
        let result: Result<()> = (|| {
            let candidate = crate::policy_store::compile_runtime(path);
            let desired = candidate.as_ref().unwrap_or(&last_good);
            if !matches_live(desired).unwrap_or(false) {
                transaction(desired, false)?;
                status(desired)?;
                eprintln!("Reconciled inet {TABLE_NAME}");
            }
            last_good = candidate?;
            Ok(())
        })();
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

pub(crate) fn execute(action: &str, path: &str) -> Result<()> {
    authority::require_authority()?;
    let rules = crate::policy_store::compile_runtime(path)?;
    match action {
        "check" => transaction(&rules, true),
        "apply" => transaction(&rules, false),
        "status" => {
            status(&rules)?;
            println!("in sync: {path}");
            Ok(())
        }
        "guard" => guard(path, rules),
        _ => Err(format!("unknown enforcement operation: {action}").into()),
    }
}
