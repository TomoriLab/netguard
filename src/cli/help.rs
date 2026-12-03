use crate::Result;

pub const TAGLINE: &str = "NetGuard™ — container network policy enforcement";
const OVERVIEW: &str = "System policy store (default /etc/netguard)
  sudo netguard init                  Create a starter policy in the system store
  netguard list                       Show installed network policies
  netguard validate @starter          Validate a named network policy offline

Create and inspect
  generate network|apparmor|selinux ...   Save with --name NAME, or use -o for a draft
  render POLICY                           Preview a new nftables table
  list [--json] [DIR]                     Read a network policy directory
  service ...                             Manage NetGuard systemd instances
  adopt netns|container|compose ...       Manage policy on an existing workload
  logs [--direction in|out]               Read kernel packet drop records
  list --apparmor [--json] [DIR]          List stored AppArmor profiles
  list --selinux [--json] [DIR]           List stored SELinux CIL modules
  lsm-status --selinux TYPE               Check global enforcing mode and current process type
  lsm-status PROFILE                      Check the current AppArmor label

Operate in the target network namespace (host root)
  doctor [POLICY]                         Check prerequisites and run a kernel dry-run
  check POLICY                            Validate with nftables without applying
  apply POLICY                            Replace the active NetGuard table once
  migrate POLICY                          Migrate matching rules from an older NetGuard version
  status POLICY                           Compare the file to the live rules
  diff POLICY                             Show which live and desired rules differ
  list --live                             Show the NetGuard table, if present
  guard POLICY                            Apply and continuously reconcile

Use @NAME to reference a network policy from the store. For local drafts, use netguard init ./policies.
Run 'netguard help COMMAND' for usage or 'man netguard' for the command reference.
In the release directory, 'sudo ./demo.sh' tests allowed and blocked connections with a temporary Docker project.";

fn command_help(name: &str) -> Result<&'static str> {
    Ok(match name {
        "service" => {
            "service ACTION [ARGS]\nManage packaged NetGuard services with the local system manager.\nservice list [--json]\nservice create|edit netns|compose NAME [SETTINGS]\nservice remove netns|compose NAME\nservice check netns|compose NAME [--json]\nservice status netns|compose NAME [--json]\nservice logs netns|compose NAME [--follow]\nservice start|stop|restart netns|compose NAME\nservice enable|disable netns|compose NAME [--now]\nChanges require host root. See 'netguard help service ACTION' for details."
        }
        "adopt" => {
            "adopt netns NAME --policy @NAME [--check|--apply|--status|--guard]\nadopt container NAME_OR_ID --policy @NAME [--docker-uid UID] [--check|--apply|--status|--guard]\nadopt compose PROJECT SERVICE --policy @NAME [--docker-uid UID] [--check|--apply|--status|--guard]\nRun on the host as root. The default is a kernel dry run. Use --apply for one-time enforcement and --status to compare live rules. Compose selects exactly one running replica. Use --docker-uid for a local rootless Docker owner. All workloads sharing the namespace share its rules. Use --guard to monitor the target and reapply policy after namespace replacement."
        }
        "init" => {
            "init [DIR]\nCreate a default-deny starter policy. DIR defaults to /etc/netguard (or NETGUARD_POLICY_DIR). For a local draft, use init ./policies. Existing policies are preserved."
        }
        "list" => {
            "list [--json] [DIR]\nList .policy files on disk, sorted by name, with validation results. Example: netguard list policies\nIf DIR is omitted, use NETGUARD_POLICY_DIR or /etc/netguard.\nlist --apparmor [--json] [DIR]  List stored AppArmor files.\nlist --selinux [--json] [DIR]  List stored SELinux CIL files.\nlist --live  Show the NetGuard table in the current network namespace (host root).\nShow any legacy inet netguard_lab table with a migration notice. If neither table exists, print a message and exit 0.\nTo inspect a container policy, run this in the guard's network namespace."
        }
        "generate" => super::generate::HELP,
        "validate" => {
            "validate POLICY [POLICY ...]\nCheck network policy files offline. No root, nftables or running services required.\nExample: netguard validate policies/*.policy"
        }
        "render" => {
            "render POLICY\nPrint a create-only nftables transaction for a fresh network namespace. Use apply or guard to update a live policy."
        }
        "diff" => {
            "diff POLICY\nCompare live nftables rules with the desired policy in the current network namespace. Run as host root. Lines starting with '-' show live rules. Lines starting with '+' show desired rules. Exit codes: 0 in sync, 1 differences, 2 comparison error."
        }
        "logs" => {
            "logs [--direction in|out] [--lines N] [--follow]\nRead NetGuard packet drops from the host kernel log for the current boot. Show the last 50 matches by default. Use --lines 0 --follow for new drops only. The direction is relative to the protected network namespace. Use 'service logs' for a unit's journal."
        }
        "doctor" => {
            "doctor [POLICY]\nPrint local capabilities and test whether the target kernel accepts the rules. Run as host root in the target network namespace."
        }
        "check" => {
            "check POLICY\nAsk the target kernel to validate the transaction without applying it. Requires host root. Use validate for an offline syntax check."
        }
        "apply" => {
            "apply POLICY\nReplace the NetGuard table once in the CURRENT network namespace. Requires host root. An existing table must have the NetGuard ownership marker. A matching legacy table can be migrated automatically. See netguard help migrate."
        }
        "migrate" => {
            "migrate POLICY\nStop the old guard and pause other writers to these tables until migration finishes. Run as host root in the target network namespace with the policy currently in effect.\nMove matching legacy rules to the managed table in one transaction. For an unmarked preview table, run this only after confirming it belongs to NetGuard. If both tables exist, both must match POLICY. Migration fails if neither exists or any rules differ.\nVerify with netguard status POLICY before applying any policy changes."
        }
        "guard" => {
            "guard POLICY\nInstall, verify and continuously reconcile the policy in the CURRENT network namespace. Requires host root. Under systemd, sends READY=1 after verification.\nDuring an upgrade, stop the old guard first. See netguard help migrate."
        }
        "status" => {
            "status POLICY\nCompare the file with the live NetGuard table in the current namespace. Requires host root. Exits 0 on a match or nonzero if the table is absent or the rules differ."
        }
        "lsm-status" => {
            "lsm-status PROFILE\nCheck whether the current process has the requested AppArmor profile in enforce mode.\nlsm-status --selinux TYPE\nRequire global SELinux enforcing mode and the current process type."
        }
        _ => {
            return Err(format!(
                "unknown command '{name}'. Run 'netguard --help' for available commands."
            )
            .into());
        }
    })
}

fn service_help(verb: &str) -> Result<&'static str> {
    Ok(match verb {
        "create" => {
            "service create netns|compose NAME [--description TEXT] [--start-timeout SECONDS]\nRegister an instance of a packaged template with systemd. Creation leaves the workload stopped or running as before. Use 'service check' to inspect its prerequisites."
        }
        "edit" => {
            "service edit netns|compose NAME [--description TEXT | --reset-description] [--start-timeout SECONDS | --reset-start-timeout]\nChange at least one registered setting. Reset restores the inherited systemd value. Run 'service status' to inspect effective values."
        }
        "remove" => {
            "service remove netns|compose NAME\nRemove the NetGuard registration of a stopped, disabled instance. The workload policy, Compose files and administrator drop-ins stay in place. Use 'service disable' and 'service stop' first if necessary."
        }
        "check" => {
            "service check netns|compose NAME [--json]\nInspect the packaged unit and its startup prerequisites before starting an instance."
        }
        "list" => "service list [--json]\nList registered, loaded, or enabled NetGuard instances.",
        "status" => {
            "service status netns|compose NAME [--json]\nShow unit state, boot enablement, registration, effective settings and unit file. Compose container health is checked separately."
        }
        "logs" => {
            "service logs netns|compose NAME [--follow]\nRead the service journal with your current permissions. Packet drops appear in the host kernel log."
        }
        "start" => {
            "service start netns|compose NAME\nStart one configured instance and wait for the systemd job to finish."
        }
        "stop" => {
            "service stop netns|compose NAME\nStopping a namespace guard leaves the last nftables rules in place. Stopping a Compose instance takes the project down."
        }
        "restart" => {
            "service restart netns|compose NAME\nRestart the guard in its namespace or recreate the Compose project. Recreating the project interrupts its workloads."
        }
        "enable" => {
            "service enable netns|compose NAME [--now]\nEnable startup at boot. Add --now to also start the instance."
        }
        "disable" => {
            "service disable netns|compose NAME [--now]\nDisable startup at boot. Add --now to also stop the instance."
        }
        _ => return Err("unknown service action. See 'netguard help service'.".into()),
    })
}

pub fn show(path: &[String]) -> Result<()> {
    let text = match path {
        [] => format!("{TAGLINE}\n\n{OVERVIEW}"),
        [name] => format!("Usage: netguard {}", command_help(name)?),
        [cmd, verb] if cmd == "service" => format!("Usage: netguard {}", service_help(verb)?),
        [cmd, opt] if cmd == "list" && opt == "--apparmor" => "Usage: netguard list --apparmor [--json] [DIR]\nShow stored AppArmor profiles. Use lsm-status PROFILE to check the current process label.".into(),
        [cmd, opt] if cmd == "list" && opt == "--selinux" => "Usage: netguard list --selinux [--json] [DIR]\nList SELinux CIL files on disk.".into(),
        [cmd, opt] if cmd == "lsm-status" && opt == "--selinux" => "Usage: netguard lsm-status --selinux TYPE\nRequire global SELinux enforcing mode and the current process type.".into(),
        [cmd, family, role @ ..] if cmd == "generate" && family == "selinux" && (role.is_empty() || matches!(role, [name] if name == "guard")) => format!("Usage: netguard {}\nGenerate the netguard_guard_t container policy module.",crate::selinux::generate::USAGE),
        [cmd, family, role] if cmd == "generate" && family == "apparmor" && matches!(role.as_str(),"guard"|"echo"|"app") => format!("Usage: netguard {}",crate::apparmor::generate::USAGE),
        [name, kind] if name == "generate" && kind == "network" => format!(
            "Usage: netguard {}\n\nExample: netguard generate network --egress tcp 192.0.2.8 443 -o api.policy",
            "generate network [--ingress|--egress tcp|udp ADDRESS[/PREFIX] PORT]... [--loopback] [--neighbor-discovery] [--no-log] [--name NAME | -o FILE]"
        ),
        [name, kind] if name == "generate" && kind == "apparmor" => format!(
            "Usage: netguard {}\n\nExample: netguard generate apparmor app reader /usr/bin/cat --read /etc/app.conf -o reader.apparmor",
            crate::apparmor::generate::USAGE
        ),
        _ => return Err("expected 'help COMMAND' or 'help generate network|apparmor|selinux'".into()),
    };
    let invoked = std::env::args().next().unwrap_or_else(|| "netguard".into());
    // Keep terminal controls and Unicode direction markers out of displayed commands.
    let invoked = if invoked.chars().any(|character| {
        character.is_control()
            || matches!(
                character,
                '\u{061c}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{feff}'
            )
    }) {
        "netguard".into()
    } else {
        invoked
    };
    let display = if invoked
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"_-/.".contains(&c))
    {
        invoked
    } else {
        format!("'{}'", invoked.replace('\'', "'\\''"))
    };
    let display = format!("{display} ");
    let mut output = String::new();
    let mut rest = text.as_str();
    while let Some((before, after)) = rest.split_once("netguard ") {
        output.push_str(before);
        output.push_str(if before.ends_with('/') {
            "netguard "
        } else {
            &display
        });
        rest = after;
    }
    println!("{output}{rest}");
    Ok(())
}

pub fn usage_error(command: &str) -> Box<dyn std::error::Error> {
    match command_help(command) {
        Ok(_) => {
            format!("invalid arguments for '{command}'. Run 'netguard help {command}'.").into()
        }
        Err(error) => error,
    }
}
