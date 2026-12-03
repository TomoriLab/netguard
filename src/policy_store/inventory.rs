use super::{DEFAULT_DIR, policy_dir};
use crate::Result;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Options {
    pub(crate) dir: Option<PathBuf>,
    pub(crate) json: bool,
}

impl Options {
    pub(crate) fn parse(args: &[String]) -> Result<Self> {
        let mut options = Self::default();
        let mut flags = true;
        for arg in args {
            match arg.as_str() {
                "--" if flags => flags = false,
                "--json" if flags && !options.json => options.json = true,
                option if flags && option.starts_with('-') => {
                    return Err(format!(
                        "unknown or repeated list option {option:?} (usage: list [--json] [DIR])"
                    )
                    .into());
                }
                _ if options.dir.is_none() && !arg.is_empty() => options.dir = Some(arg.into()),
                _ => return Err("list expects at most one non-empty policy directory".into()),
            }
        }
        Ok(options)
    }
}

#[derive(Debug)]
struct Entry {
    name: String,
    path: String,
    error: Option<String>,
}

fn read_entries(directory: &Path, named_store: bool) -> Result<Vec<Entry>> {
    let files = fs::read_dir(directory)
        .map_err(|error| format!("cannot list policy directory {directory:?}: {error}"))?;
    let mut entries = Vec::new();
    for item in files {
        let path = item?.path();
        if path.extension().is_none_or(|ext| ext != "policy") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| format!("policy filename is not valid UTF-8: {path:?}"))?
            .to_owned();
        let path = path
            .to_str()
            .ok_or_else(|| format!("policy path is not valid UTF-8: {path:?}"))?;
        let error = if named_store {
            // Apply the same ownership and regular-file checks used by live @name policies.
            super::files::compile_named(path)
                .err()
                .map(|error| error.to_string())
        } else {
            match fs::metadata(path) {
                Ok(metadata) if metadata.is_file() => crate::network_policy::compile(path)
                    .err()
                    .map(|error| error.to_string()),
                Ok(_) => Some("expected a regular policy file".into()),
                Err(error) => Some(error.to_string()),
            }
        };
        entries.push(Entry {
            name,
            path: path.into(),
            error,
        });
    }
    Ok(entries)
}

fn inventory(directory: &Path, include_legacy: bool) -> Result<Vec<Entry>> {
    let mut entries = read_entries(directory, directory == Path::new(DEFAULT_DIR))?;
    if include_legacy {
        let legacy = directory.join("policies.d");
        match fs::metadata(&legacy) {
            Ok(info) if info.is_dir() => entries.extend(read_entries(&legacy, false)?),
            Ok(_) => return Err(format!("expected a legacy policy directory at {legacy:?}").into()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            Err(err) => return Err(format!("cannot inspect {legacy:?}: {err}").into()),
        }
    }
    entries.sort_by(|first, second| (&first.name, &first.path).cmp(&(&second.name, &second.path)));
    Ok(entries)
}

pub(crate) fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn render(directory: &str, entries: &[Entry], json: bool) -> String {
    let mut out = String::new();
    if json {
        write!(out, "{{\"directory\":{},\"policies\":[", quoted(directory)).unwrap();
        for (index, entry) in entries.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            write!(
                out,
                "{{\"name\":{},\"path\":{},\"valid\":{},\"error\":{}}}",
                quoted(&entry.name),
                quoted(&entry.path),
                entry.error.is_none(),
                entry.error.as_deref().map_or_else(|| "null".into(), quoted)
            )
            .unwrap();
        }
        out.push_str("]}\n");
    } else {
        writeln!(out, "Policy files in {} (on disk)", quoted(directory)).unwrap();
        if entries.is_empty() {
            out.push_str("No .policy files found.\n");
        }
        for entry in entries {
            match &entry.error {
                Some(reason) => {
                    writeln!(out, "invalid\t{}\t{}", quoted(&entry.path), quoted(reason)).unwrap()
                }
                None => writeln!(out, "valid\t{}", quoted(&entry.path)).unwrap(),
            }
        }
    }
    out
}

pub fn list(args: &[String]) -> Result<()> {
    let options = Options::parse(args)?;
    let configured = options.dir.is_none();
    let dir = options.dir.unwrap_or_else(policy_dir);
    let directory = dir.to_str().ok_or("policy directory is not valid UTF-8")?;
    let entries = inventory(&dir, configured && directory == DEFAULT_DIR)?;
    print!("{}", render(directory, &entries, options.json));
    let invalid = entries.iter().filter(|entry| entry.error.is_some()).count();
    if invalid > 0 {
        return Err(format!("{invalid} invalid policy file(s)").into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/policy_store/inventory.rs"]
mod tests;
