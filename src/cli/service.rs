use crate::Result;
use crate::output::quoted;
use crate::service::instance_config::{Operation, Updates};
use crate::service::{self, Change, Target, Unit};

fn option(args: &[String], expected: &str) -> Result<bool> {
    match args {
        [] => Ok(false),
        [flag] if flag == expected => Ok(true),
        _ => Err(format!("expected an optional {expected}").into()),
    }
}

fn json(unit: &Unit) -> String {
    let fields = [
        ("type", unit.name.kind.label()),
        ("name", unit.name.name.as_str()),
        ("unit", &unit.name.unit()),
        ("load", &unit.load),
        ("active", &unit.active),
        ("sub", &unit.sub),
        ("enabled", &unit.enabled),
        ("result", &unit.result),
        ("fragment", &unit.fragment),
        ("description", &unit.description),
        ("start_timeout", &unit.start_timeout),
    ];
    let entries = fields.map(|(key, value)| format!("\"{key}\":{}", quoted(value)));
    format!(
        "{{{},\"registered\":{}}}",
        entries.join(","),
        unit.registered
    )
}

fn table(units: &[Unit]) {
    if units.is_empty() {
        println!("No NetGuard service instances found.");
        return;
    }
    println!("TYPE\tNAME\tSTATE\tAUTOSTART\tREGISTERED");
    for unit in units {
        println!(
            "{}\t{}\t{} ({})\t{}\t{}",
            unit.name.kind.label(),
            unit.name.name,
            unit.active,
            unit.sub,
            unit.enabled,
            if unit.registered { "yes" } else { "no" }
        );
    }
}

fn check(target: &Target, as_json: bool) -> Result<()> {
    use service::preflight::{State, examine};
    let checks = examine(target);
    let state = checks
        .iter()
        .map(|item| item.state)
        .max()
        .unwrap_or(State::Unknown);
    if as_json {
        let rows = checks
            .iter()
            .map(|item| {
                format!(
                    "{{\"id\":{},\"result\":{},\"detail\":{}}}",
                    quoted(item.id),
                    quoted(item.state.label()),
                    quoted(&item.detail)
                )
            })
            .collect::<Vec<_>>();
        println!(
            "{{\"type\":{},\"name\":{},\"unit\":{},\"result\":{},\"checks\":[{}]}}",
            quoted(target.kind.label()),
            quoted(&target.name),
            quoted(&target.unit()),
            quoted(state.label()),
            rows.join(",")
        );
    } else {
        println!("{}  {}", target.unit(), state.label());
        for item in checks {
            println!(
                "{}  {}  {}",
                item.state.label(),
                item.id,
                quoted(&item.detail)
            );
        }
    }
    if state != State::Pass {
        return Err(format!("startup preflight for {}: {}", target.unit(), state.label()).into());
    }
    Ok(())
}

fn settings(args: &[String], editing: bool) -> Result<Updates> {
    if editing && args.is_empty() {
        return Err(
            "edit requires a setting to change or reset. See 'netguard help service edit'.".into(),
        );
    }
    let mut updates = Updates::default();
    let mut words = args.iter();
    while let Some(flag) = words.next() {
        match flag.as_str() {
            "--description" if updates.description.is_none() => {
                let value = words.next().ok_or("--description requires text")?;
                updates.description = Some(Some(value.clone()));
            }
            "--start-timeout" if updates.start_timeout.is_none() => {
                let seconds = words
                    .next()
                    .and_then(|word| word.parse::<u32>().ok())
                    .filter(|&n| n > 0)
                    .ok_or(
                        "--start-timeout requires a positive number of seconds (1..4294967295)",
                    )?;
                updates.start_timeout = Some(Some(seconds));
            }
            "--reset-description" if editing && updates.description.is_none() => {
                updates.description = Some(None);
            }
            "--reset-start-timeout" if editing && updates.start_timeout.is_none() => {
                updates.start_timeout = Some(None);
            }
            _ => {
                return Err(
                    format!("unknown, repeated or conflicting service setting: {flag:?}").into(),
                );
            }
        }
    }
    Ok(updates)
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let Some((verb, operands)) = args.split_first() else {
        return super::help::show(&["service".into()]);
    };
    if verb == "list" {
        let as_json = option(operands, "--json")?;
        let units = service::list()?;
        if as_json {
            println!("[{}]", units.iter().map(json).collect::<Vec<_>>().join(","));
        } else {
            table(&units);
        }
        return Ok(());
    }

    let [kind, name, flags @ ..] = operands else {
        return Err(
            "expected 'service ACTION netns|compose NAME'. See 'netguard help service'.".into(),
        );
    };
    let target = Target::new(kind, name)?;
    match verb.as_str() {
        "create" | "edit" | "remove" => {
            let (operation, updates) = match verb.as_str() {
                "create" => (Operation::Create, settings(flags, false)?),
                "edit" => (Operation::Edit, settings(flags, true)?),
                _ if flags.is_empty() => (Operation::Remove, Updates::default()),
                _ => return Err("remove accepts a service type and an instance name".into()),
            };
            service::configure(&target, operation, &updates)?;
            println!("{}: {verb} completed", target.unit());
            Ok(())
        }
        "check" => check(&target, option(flags, "--json")?),
        "status" => {
            let as_json = option(flags, "--json")?;
            let unit = service::show(&target)?;
            if as_json {
                println!("{}", json(&unit));
            } else {
                println!(
                    "{}  {} ({})  autostart={}",
                    target.unit(),
                    unit.active,
                    unit.sub,
                    unit.enabled
                );
                println!(
                    "load={}  result={}  fragment={}",
                    unit.load,
                    unit.result,
                    quoted(&unit.fragment)
                );
                println!(
                    "registered={}  description={}  start_timeout={}",
                    unit.registered,
                    quoted(&unit.description),
                    unit.start_timeout
                );
            }
            Ok(())
        }
        "logs" => service::logs(&target, option(flags, "--follow")?),
        action => {
            let change = Change::parse(action)
                .ok_or("unknown service action. See 'netguard help service'.")?;
            let now = match change {
                Change::Enable | Change::Disable => option(flags, "--now")?,
                _ if flags.is_empty() => false,
                _ => {
                    return Err(
                        format!("{action} accepts a service type and an instance name").into(),
                    );
                }
            };
            service::change(change, &target, now)?;
            let modifier = if now { " --now" } else { "" };
            println!("{}: {action}{modifier} completed", target.unit());
            Ok(())
        }
    }
}
