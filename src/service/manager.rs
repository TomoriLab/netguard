use super::{Change, Target, instance_config};
use crate::{Result, system_command};
use instance_config::{Operation, Updates};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const PROPERTIES: &str = "Id,LoadState,ActiveState,SubState,UnitFileState,Result,FragmentPath,DropInPaths,NeedDaemonReload,Description,TimeoutStartUSec,Job";

pub(crate) struct Unit {
    pub(crate) name: Target,
    pub(crate) load: String,
    pub(crate) active: String,
    pub(crate) sub: String,
    pub(crate) enabled: String,
    pub(crate) result: String,
    pub(crate) fragment: String,
    pub(crate) registered: bool,
    pub(crate) description: String,
    pub(crate) start_timeout: String,
    job: String,
    id: String,
    drop_ins: String,
    needs_reload: bool,
}

fn systemctl() -> Result<Command> {
    let mut command = system_command::trusted(&["/usr/bin/systemctl", "/bin/systemctl"])?;
    command.args(["--system", "--no-pager", "--no-ask-password"]);
    Ok(command)
}

fn query(args: &[&str]) -> Result<String> {
    let output = systemctl()?.args(args).output()?;
    // list-unit-files exits with 1 and no diagnostic when its patterns match nothing.
    if args.first() == Some(&"list-unit-files")
        && output.status.code() == Some(1)
        && output.stdout.is_empty()
        && output.stderr.is_empty()
    {
        return Ok(String::new());
    }
    if !output.status.success() {
        return Err(format!(
            "systemctl {} failed ({}): {}",
            args.join(" "),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

pub(super) fn docker_load_state() -> Result<String> {
    Ok(
        query(&["show", "--property=LoadState", "--value", "docker.service"])?
            .trim_end()
            .to_owned(),
    )
}

pub(super) fn inspect(target: &Target) -> Result<Unit> {
    let output = query(&[
        "show",
        "--all",
        "--property",
        PROPERTIES,
        "--",
        &target.unit(),
    ])?;
    let properties: BTreeMap<_, _> = output.lines().filter_map(|l| l.split_once('=')).collect();
    let get = |key: &str| -> Result<String> {
        Ok(properties
            .get(key)
            .ok_or_else(|| format!("systemd did not return {key}"))?
            .to_string())
    };
    Ok(Unit {
        name: target.clone(),
        registered: instance_config::is_managed(target, &instance_config::path(target))?,
        description: get("Description")?,
        start_timeout: get("TimeoutStartUSec")?,
        job: get("Job")?,
        id: get("Id")?,
        load: get("LoadState")?,
        active: get("ActiveState")?,
        sub: get("SubState")?,
        enabled: get("UnitFileState")?,
        result: get("Result")?,
        fragment: get("FragmentPath")?,
        drop_ins: get("DropInPaths")?,
        needs_reload: get("NeedDaemonReload")? != "no",
    })
}

pub(crate) fn show(target: &Target) -> Result<Unit> {
    let unit = inspect(target)?;
    let requested = target.unit();
    if unit.load == "not-found" {
        return Err(format!(
            "systemd unit {requested} was not found; install the NetGuard service templates"
        )
        .into());
    }
    if unit.id != requested {
        return Err(format!("{requested} resolves to another systemd unit: {}", unit.id).into());
    }
    Ok(unit)
}

fn visible_entries(path: &Path) -> Result<Option<fs::ReadDir>> {
    match fs::read_dir(path) {
        Ok(entries) => Ok(Some(entries)),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::PermissionDenied
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

fn collect_enabled(directory: &Path, names: &mut BTreeSet<Target>) -> Result<()> {
    let Some(entries) = visible_entries(directory)? else {
        return Ok(());
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if !matches!(
            path.extension().and_then(|s| s.to_str()),
            Some("wants" | "requires" | "upholds")
        ) || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let Some(links) = visible_entries(&path)? else {
            continue;
        };
        for link in links {
            let link = link?;
            let Some(target) = link.file_name().to_str().and_then(Target::from_unit) else {
                continue;
            };
            if link.file_type()?.is_symlink() {
                names.insert(target);
            }
        }
    }
    Ok(())
}

fn listed_targets(verb: &str, state: &str) -> Result<BTreeSet<Target>> {
    let rows = query(&[
        verb,
        state,
        "--plain",
        "--full",
        "--no-legend",
        "--",
        "netguard@*.service",
        "netguard-compose@*.service",
    ])?;
    Ok(rows
        .lines()
        .filter_map(|line| Target::from_unit(line.split_whitespace().next()?))
        .collect())
}

fn unit_paths() -> Result<Vec<PathBuf>> {
    property_paths(&query(&["show", "--property=UnitPath", "--value"])?)
}

pub(crate) fn list() -> Result<Vec<Unit>> {
    let loaded = listed_targets("list-units", "--all")?;
    let mut candidates = listed_targets("list-unit-files", "--state=enabled,enabled-runtime")?;
    // systemd can report only the template when an unloaded target enables a concrete instance.
    for directory in unit_paths()? {
        collect_enabled(&directory, &mut candidates)?;
    }
    candidates.extend(loaded.iter().cloned());
    candidates.extend(instance_config::registered()?);
    let mut units = Vec::new();
    for target in &candidates {
        let unit = inspect(target)?;
        if unit.id == target.unit()
            && (unit.registered
                || (unit.load != "not-found"
                    && (loaded.contains(target)
                        || matches!(unit.enabled.as_str(), "enabled" | "enabled-runtime"))))
        {
            units.push(unit);
        }
    }
    Ok(units)
}

// systemctl show quotes individual paths containing spaces and escapes shell metacharacters.
fn property_paths(value: &str) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut path = String::new();
    let mut quoted = false;
    let mut chars = value.trim_end_matches('\n').chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' => match chars.next() {
                Some(c @ ('\\' | '"' | '$' | '\x60')) => path.push(c),
                _ => return Err("unsupported escape in systemd configuration path".into()),
            },
            ' ' if !quoted => {
                if !path.is_empty() {
                    paths.push(PathBuf::from(std::mem::take(&mut path)));
                }
            }
            c if !c.is_control() => path.push(c),
            _ => return Err("unexpected control character in systemd configuration path".into()),
        }
    }
    if quoted {
        return Err("unterminated systemd configuration path".into());
    }
    if !path.is_empty() {
        paths.push(path.into());
    }
    if paths.iter().any(|p| !p.is_absolute()) {
        return Err("expected absolute systemd configuration paths".into());
    }
    Ok(paths)
}

fn first_fragment(paths: &[PathBuf], name: &str) -> Result<Option<PathBuf>> {
    for directory in paths {
        let path = directory.join(name);
        match fs::symlink_metadata(&path) {
            Ok(_) => return Ok(Some(path)),
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
    }
    Ok(None)
}

impl Unit {
    pub(super) fn has_external_drop_ins(&self) -> Result<bool> {
        let managed = instance_config::path(&self.name);
        for path in property_paths(&self.drop_ins)? {
            if !self.registered || path != managed {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn require_removable(&self) -> Result<()> {
        if self.active != "inactive" || self.enabled != "disabled" || !self.job.is_empty() {
            return Err(format!(
                "cannot remove {} (state={}, autostart={}, job={}): stop and disable the instance and wait for pending jobs",
                self.id, self.active, self.enabled,
                if self.job.is_empty() { "none" } else { &self.job }
            ).into());
        }
        Ok(())
    }

    pub(super) fn require_vendor_template(&self) -> Result<()> {
        if self.id != self.name.unit() {
            return Err(format!(
                "{} resolves to another systemd unit: {}",
                self.name.unit(),
                self.id
            )
            .into());
        }
        let template = self.name.kind.template();
        let vendor = Path::new("/usr/lib/systemd/system").join(template);
        if self.load != "loaded" {
            return Err(format!(
                "cannot control {}: systemd load state is {}",
                self.id, self.load
            )
            .into());
        }
        if self.needs_reload {
            return Err(format!(
                "systemd configuration for {} changed; run systemctl daemon-reload first",
                self.id
            )
            .into());
        }
        let source = fs::metadata(&self.fragment)?;
        let expected = fs::metadata(&vendor)?;
        if source.dev() != expected.dev() || source.ino() != expected.ino() {
            return Err(format!(
                "{} uses {}, not the packaged template {}",
                self.id,
                self.fragment,
                vendor.display()
            )
            .into());
        }

        // The manager can still report its cached fragment after a new instance or template masks it on disk.
        let search = unit_paths()?;
        if let Some(path) = first_fragment(&search, &self.id)? {
            return Err(
                format!("{} has an instance override at {}", self.id, path.display()).into(),
            );
        }
        let candidate = first_fragment(&search, template)?.ok_or_else(|| {
            format!(
                "{} is missing from the system manager's search path",
                vendor.display()
            )
        })?;
        let disk = fs::metadata(&candidate)?;
        if disk.dev() != expected.dev() || disk.ino() != expected.ino() {
            return Err(format!(
                "{} overrides the packaged template on disk",
                candidate.display()
            )
            .into());
        }
        crate::trusted_path::check(&candidate, "systemd configuration path")?;
        for path in property_paths(&self.drop_ins)? {
            crate::trusted_path::check(&path, "systemd configuration path")?;
        }
        Ok(())
    }
}

fn change_once(action: Change, target: &Target) -> Result<()> {
    show(target)?.require_vendor_template()?;
    query(&[action.verb(), "--", &target.unit()])?;
    Ok(())
}

pub(super) fn change(action: Change, target: &Target, now: bool) -> Result<()> {
    if !now {
        return change_once(action, target);
    }
    let next = match action {
        Change::Enable => Change::Start,
        Change::Disable => Change::Stop,
        _ => return Err("--now requires enable or disable".into()),
    };
    let outcome = change_once(action, target).and_then(|()| {
        // Enabling and disabling reload the manager. Revalidate before acting on the new unit definition.
        change_once(next, target).map_err(|error| {
            format!(
                "{} succeeded for {}, then {} failed: {error}",
                action.verb(),
                target.unit(),
                next.verb()
            )
            .into()
        })
    });
    if let Err(error) = outcome {
        if let Ok(unit) = show(target) {
            return Err(format!(
                "{error}\nstate={} ({}), autostart={}, result={}",
                unit.active, unit.sub, unit.enabled, unit.result
            )
            .into());
        }
        return Err(error);
    }
    Ok(())
}

pub(super) fn configure(target: &Target, operation: Operation, updates: &Updates) -> Result<()> {
    instance_config::change(
        target,
        operation,
        updates,
        || {
            let unit = show(target)?;
            unit.require_vendor_template()?;
            if operation == Operation::Remove {
                unit.require_removable()?;
            }
            Ok(())
        },
        || {
            query(&["daemon-reload"])?;
            let unit = show(target)?;
            unit.require_vendor_template()?;
            let managed = instance_config::path(target);
            let effective = property_paths(&unit.drop_ins)?.contains(&managed);
            if unit.registered != effective {
                return Err(format!(
                    "systemd's effective drop-ins for {} disagree with {}",
                    target.unit(),
                    managed.display()
                )
                .into());
            }
            if operation == Operation::Remove && !unit.registered {
                unit.require_removable()?;
            }
            Ok(())
        },
    )
}

pub(crate) fn logs(target: &Target, follow: bool) -> Result<()> {
    let unit = show(target)?;
    let mut command = system_command::trusted(&["/usr/bin/journalctl", "/bin/journalctl"])?;
    command.args(["--system", "--no-pager", "--lines=50", "--unit", &unit.id]);
    if follow {
        command.arg("--follow");
    }
    let status = command.status()?;
    if !status.success() {
        return Err(format!("journalctl failed ({status})").into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/service/manager.rs"]
mod tests;
