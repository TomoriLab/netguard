use crate::Result;
use std::fmt::Write;

pub(crate) const USAGE: &str = "generate apparmor guard PROFILE DEPLOYMENT_DIRECTORY [--policy ABSOLUTE_POLICY_PATH] [--name NAME | -o FILE]\n       netguard generate apparmor echo PROFILE DEPLOYMENT_DIRECTORY [--name NAME | -o FILE]\n       netguard generate apparmor app PROFILE EXECUTABLE [--read FILE] [--write FILE] [--tcp4] [--tcp6] [--udp4] [--udp6] [--name NAME | -o FILE]";

fn literal_path(path: &str) -> Result<&str> {
    if !path.starts_with('/')
        || path[1..].split('/').any(|c| matches!(c, "" | "." | ".."))
        || !path
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/_.-+ ".contains(&c))
    {
        return Err(
            "expected an absolute literal path with no glob, parent or empty component".into(),
        );
    }
    Ok(path)
}

pub(crate) fn render(args: &[String]) -> Result<String> {
    let [role, name, path, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    if !crate::profile_name::is_valid(name) {
        return Err("invalid AppArmor profile name".into());
    }
    let path = literal_path(path)?;
    match role.as_str() {
        "guard" | "echo" => {
            let policy_file = match rest {
                [] => None,
                [flag, file] if role == "guard" && flag == "--policy" => Some(literal_path(file)?),
                _ => return Err(
                    "expected --policy ABSOLUTE_POLICY_PATH for guard, or no role-specific option"
                        .into(),
                ),
            };
            let (template, label) = if role == "guard" {
                (
                    include_str!("../../deploy/apparmor/profiles/netguard-native-guard"),
                    "netguard-native-guard",
                )
            } else {
                (
                    include_str!("../../deploy/apparmor/profiles/netguard-native-echo"),
                    "netguard-native-echo",
                )
            };
            let mut out = String::new();
            for line in template.lines() {
                if let Some((suffix, mode)) = line
                    .trim_start()
                    .strip_prefix("/opt/netguard-native-demo/")
                    .and_then(|s| s.split_once(' '))
                {
                    if let (Some(file), "group.policy") = (policy_file, suffix) {
                        writeln!(out, "    \"{file}\" {mode}")?;
                    } else {
                        writeln!(out, "    \"{path}/{suffix}\" {mode}")?;
                    }
                } else {
                    writeln!(out, "{}", line.replace(label, name))?;
                }
            }
            Ok(out)
        }
        "app" => {
            let mut out = format!(
                "abi <abi/4.0>,\ninclude <tunables/global>\nprofile {name} {{\n    include <abstractions/base>\n    \"{path}\" mrix,\n"
            );
            let mut args = rest;
            while let Some((flag, tail)) = args.split_first() {
                args = tail;
                match flag.as_str() {
                    "--read" | "--write" => {
                        let (file, tail) = args.split_first().ok_or(USAGE)?;
                        let mode = if flag == "--read" { "r" } else { "w" };
                        writeln!(out, "    \"{}\" {mode},", literal_path(file)?)?;
                        args = tail;
                    }
                    "--tcp4" => out.push_str("    network inet stream,\n"),
                    "--tcp6" => out.push_str("    network inet6 stream,\n"),
                    "--udp4" => out.push_str("    network inet dgram,\n"),
                    "--udp6" => out.push_str("    network inet6 dgram,\n"),
                    _ => return Err(USAGE.into()),
                }
            }
            out.push_str("}\n");
            Ok(out)
        }
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
#[path = "../../tests/unit/apparmor/generation.rs"]
mod tests;
