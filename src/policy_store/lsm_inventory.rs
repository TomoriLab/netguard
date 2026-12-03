use super::inventory::Options;
use super::policy_dir;
use crate::Result;
use crate::output::quoted;
use std::fs;
use std::path::Path;

fn entries(directory: &Path, family: &str, extension: &str) -> Result<Vec<(String, String)>> {
    let files = fs::read_dir(directory)
        .map_err(|error| format!("cannot list {family} directory {directory:?}: {error}"))?;
    let mut profiles = Vec::new();
    for item in files {
        let file = item?;
        let path = file.path();
        if path.extension().is_none_or(|ext| ext != extension) || !file.file_type()?.is_file() {
            continue;
        }
        let name = file
            .file_name()
            .into_string()
            .map_err(|name| format!("{family} filename is not valid UTF-8: {name:?}"))?;
        let path = path
            .into_os_string()
            .into_string()
            .map_err(|path| format!("{family} path is not valid UTF-8: {path:?}"))?;
        profiles.push((name, path));
    }
    profiles.sort_unstable();
    Ok(profiles)
}

pub(crate) fn list(args: &[String], family: &str, extension: &str) -> Result<()> {
    let options = Options::parse(args)?;
    let directory = options.dir.unwrap_or_else(policy_dir);
    let label = directory
        .to_str()
        .ok_or_else(|| format!("{family} directory must be UTF-8"))?;
    let profiles = entries(&directory, family, extension)?;
    if options.json {
        let records = profiles
            .iter()
            .map(|(name, path)| format!("{{\"name\":{},\"path\":{}}}", quoted(name), quoted(path)))
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "{{\"directory\":{},\"profiles\":[{records}]}}",
            quoted(label)
        );
    } else if profiles.is_empty() {
        println!("No .{extension} files in {label:?}");
    } else {
        println!("{family} files in {label:?} (on disk)");
        for (name, path) in profiles {
            println!("{name:?}\t{path:?}");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/policy_store/lsm_inventory.rs"]
mod tests;
