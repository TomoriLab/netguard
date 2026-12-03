mod generate;
mod help;
mod service;

use crate::{Result, apparmor, enforcement, network_policy, policy_store};
use std::{env, process::ExitCode};

pub(crate) fn run() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("netguard: {error}");
            // diff reserves exit code 1 for an observed difference.
            if args.first().is_some_and(|command| command == "diff") {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn dispatch(args: &[String]) -> Result<ExitCode> {
    let Some((command, rest)) = args.split_first() else {
        return help::show(&[]).map(|()| ExitCode::SUCCESS);
    };
    if command == "help" {
        return help::show(rest).map(|()| ExitCode::SUCCESS);
    }
    if matches!(args.last().map(String::as_str), Some("--help" | "-h"))
        && !args.iter().any(|s| s == "--")
    {
        let path = &args[..args.len() - 1];
        if matches!(path, [family, _, ..] if family == "service") {
            return help::show(&path[..2]).map(|()| ExitCode::SUCCESS);
        }
        let topic = if matches!(command.as_str(), "diff" | "logs" | "adopt") {
            &args[..1]
        } else {
            path
        };
        return help::show(topic).map(|()| ExitCode::SUCCESS);
    }
    if command == "diff" {
        let [policy] = rest else {
            return Err(help::usage_error(command));
        };
        return enforcement::diff(policy).map(|matches| {
            if matches {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        });
    }
    execute(command, args).map(|()| ExitCode::SUCCESS)
}

fn execute(command: &str, args: &[String]) -> Result<()> {
    if matches!(args, [arg] if arg == "--version") {
        println!("netguard {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    match args {
        [action, args @ ..] if action == "adopt" => return crate::adoption::run(args),
        [action, args @ ..] if action == "logs" => return crate::packet_logs::run(args),
        [action, args @ ..] if action == "service" => return service::run(args),
        [action, args @ ..] if action == "init" => return policy_store::files::run(args),
        [action, args @ ..] if action == "validate" && !args.is_empty() => {
            let mut invalid = 0;
            for path in args {
                match policy_store::resolve(path).and_then(|path| network_policy::compile(&path)) {
                    Ok(_) => println!("valid: {path}"),
                    Err(error) => {
                        eprintln!("{error}");
                        invalid += 1;
                    }
                }
            }
            if invalid != 0 {
                return Err(format!("{invalid} invalid policy file(s)").into());
            }
            return Ok(());
        }
        [action, args @ ..] if action == "generate" => return generate::emit(args),
        [action, flag] if action == "list" && flag == "--live" => {
            return enforcement::nft::list();
        }
        [action, flag, rest @ ..] if action == "list" && flag == "--apparmor" => {
            return policy_store::lsm_inventory::list(rest, "AppArmor", "apparmor");
        }
        [action, flag, rest @ ..] if action == "list" && flag == "--selinux" => {
            return policy_store::lsm_inventory::list(rest, "SELinux", "cil");
        }
        [action, flag, domain] if action == "lsm-status" && flag == "--selinux" => {
            return crate::selinux::require_type(domain);
        }
        [action, rest @ ..] if action == "list" => return policy_store::inventory::list(rest),
        [action, profile] if action == "lsm-status" => return apparmor::require_profile(profile),
        [action, rest @ ..] if action == "doctor" => {
            let paths = rest
                .iter()
                .map(|arg| policy_store::resolve(arg))
                .collect::<Result<Vec<_>>>()?;
            return enforcement::doctor::run(&paths);
        }
        _ => {}
    }
    let [action, path] = args else {
        return Err(help::usage_error(command));
    };
    match action.as_str() {
        "render" => {
            print!(
                "{}",
                network_policy::compile(&policy_store::resolve(path)?)?
            );
            Ok(())
        }
        "guard" | "apply" | "migrate" | "status" | "check" => enforcement::execute(action, path),
        _ => Err(help::usage_error(command)),
    }
}
