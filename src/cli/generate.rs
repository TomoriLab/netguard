use crate::{Result, apparmor, network_policy, policy_store};

pub(super) const HELP: &str = "generate network|apparmor|selinux [options] [--name NAME | -o FILE]\nUse 'netguard help generate network' or the corresponding apparmor or selinux help for flags.\nSave with --name NAME in the policy store (default /etc/netguard) or -o/--output FILE at an explicit path. With neither option, preview on stdout.";

pub fn emit(args: &[String]) -> Result<()> {
    let mut options = Vec::new();
    let mut destination = None;
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if matches!(word.as_str(), "--output" | "-o" | "--name") {
            if destination.is_some() {
                return Err("choose one output destination: --name NAME or -o FILE".into());
            }
            let value = words
                .next()
                .filter(|s| !s.is_empty() && !s.starts_with('-'))
                .ok_or_else(|| format!("{word} requires a value"))?;
            destination = Some((word.as_str(), value));
        } else {
            options.push(word.clone());
        }
    }
    let (content, extension) = match options.split_first() {
        Some((kind, args)) if kind == "network" => {
            (network_policy::generate::render(args)?, "policy")
        }
        Some((kind, args)) if kind == "apparmor" => (apparmor::generate::render(args)?, "apparmor"),
        Some((kind, args)) if kind == "selinux" => (crate::selinux::generate::render(args)?, "cil"),
        _ => return Err(HELP.into()),
    };
    if let Some((flag, value)) = destination {
        let target = if flag == "--name" {
            policy_store::named_path(value, extension)?
        } else {
            std::path::PathBuf::from(value)
        };
        let path = target.display();
        if let Err(error) = policy_store::files::write_new(&target, &content) {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                return Err(format!("{path}: already exists. Choose a new output path.").into());
            }
            if flag == "--name" && error.kind() == std::io::ErrorKind::NotFound {
                return Err(format!(
                    "policy store not initialized: run 'netguard init' for this store ({path})"
                )
                .into());
            }
            return Err(format!("cannot create {path}: {error}").into());
        }
        println!("Created {path}");
    } else {
        print!("{content}");
    }
    Ok(())
}
