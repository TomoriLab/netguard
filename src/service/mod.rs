pub(crate) mod instance_config;
mod manager;
pub(crate) mod preflight;

use crate::{Result, linux_identity::host_root, profile_name};
pub(crate) use manager::{Unit, list, logs, show};
use std::fs;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Kind {
    Netns,
    Compose,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Netns => "netns",
            Self::Compose => "compose",
        }
    }

    pub(crate) fn template(self) -> &'static str {
        match self {
            Self::Netns => "netguard@.service",
            Self::Compose => "netguard-compose@.service",
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Target {
    pub(crate) kind: Kind,
    pub(crate) name: String,
}

impl Target {
    pub(crate) fn new(kind: &str, name: &str) -> Result<Self> {
        let kind = match kind {
            "netns" => Kind::Netns,
            "compose" => Kind::Compose,
            _ => return Err("service type must be netns or compose".into()),
        };
        if !profile_name::is_valid(name) {
            return Err("invalid service instance name: use up to 128 ASCII letters, digits, dots, dashes or underscores, starting with a letter or digit".into());
        }
        if kind == Kind::Compose && name.bytes().any(|c| c.is_ascii_uppercase() || c == b'.') {
            return Err("invalid Compose instance name: use lowercase letters, digits, dashes or underscores".into());
        }
        Ok(Self {
            kind,
            name: name.into(),
        })
    }

    pub(crate) fn unit(&self) -> String {
        self.kind
            .template()
            .replace('@', &format!("@{}", self.name))
    }

    fn from_unit(unit: &str) -> Option<Self> {
        let (prefix, name) = unit.strip_suffix(".service")?.split_once('@')?;
        let kind = match prefix {
            "netguard" => "netns",
            "netguard-compose" => "compose",
            _ => return None,
        };
        Self::new(kind, name).ok()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Change {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

impl Change {
    pub(crate) fn parse(action: &str) -> Option<Self> {
        match action {
            "start" => Some(Self::Start),
            "stop" => Some(Self::Stop),
            "restart" => Some(Self::Restart),
            "enable" => Some(Self::Enable),
            "disable" => Some(Self::Disable),
            _ => None,
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

fn require_host_root() -> Result<()> {
    if !host_root(
        &fs::read_to_string("/proc/self/status")?,
        &fs::read_to_string("/proc/self/uid_map")?,
    ) {
        return Err(
            "service changes require host root (effective UID 0 and a full identity UID map)"
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn change(action: Change, target: &Target, now: bool) -> Result<()> {
    require_host_root()?;
    instance_config::with_lock(|| manager::change(action, target, now))
}

pub(crate) fn configure(
    target: &Target,
    operation: instance_config::Operation,
    updates: &instance_config::Updates,
) -> Result<()> {
    require_host_root()?;
    manager::configure(target, operation, updates)
}

#[cfg(test)]
#[path = "../../tests/unit/service/target.rs"]
mod tests;
