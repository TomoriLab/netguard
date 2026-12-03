use super::{CLONE_NEWNET, Request, enter, setns};
use crate::{Result, enforcement};
use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::MetadataExt;
use std::{thread, time::Duration};

const CALLER_NAMESPACE: &str = "/proc/thread-self/ns/net";

struct Applied {
    // The open descriptor prevents reuse of this namespace's inode while its policy is cached.
    namespace: File,
    rules: String,
}

fn same_namespace(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

fn restore_host(host: &File) -> Result<()> {
    let origin = host.metadata()?;
    if fs::metadata(CALLER_NAMESPACE).is_ok_and(|current| same_namespace(&origin, &current)) {
        return Ok(());
    }
    // This descriptor was opened in the trusted caller's namespace before the first lookup.
    if unsafe { setns(host.as_raw_fd(), CLONE_NEWNET) } == -1 {
        return Err(format!(
            "cannot restore the caller's network namespace: {}",
            io::Error::last_os_error()
        )
        .into());
    }
    Ok(())
}

pub(super) fn run(request: &Request<'_>) -> Result<()> {
    let host = File::open(CALLER_NAMESPACE)?;
    let mut applied: Option<Applied> = None;
    let mut diagnostic = String::new();

    loop {
        let result: Result<_> = (|| {
            let namespace = request.resolve()?;
            let target = namespace.metadata()?;
            let previous = match &applied {
                Some(state) if same_namespace(&target, &state.namespace.metadata()?) => {
                    Some(state.rules.as_str())
                }
                _ => None,
            };
            let inode = enter(&namespace)?;
            let rules = enforcement::reconcile(request.policy, previous)?;
            Ok((Applied { namespace, rules }, inode, previous.is_none()))
        })();
        // Returning here on a restoration failure prevents another host-side target lookup.
        restore_host(&host)?;
        match result {
            Ok((state, inode, changed_namespace)) => {
                if applied.is_none() {
                    enforcement::notify_ready()?;
                }
                if changed_namespace || !diagnostic.is_empty() {
                    eprintln!("Guarding network namespace {inode}: {}", request.policy);
                }
                applied = Some(state);
                diagnostic.clear();
            }
            Err(error) if applied.is_none() => return Err(error),
            Err(error) => {
                let message = error.to_string();
                if message != diagnostic {
                    eprintln!("Adoption guard: {message}");
                    diagnostic = message;
                }
            }
        }
        thread::sleep(Duration::from_secs(2));
    }
}
