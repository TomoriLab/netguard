use crate::Result;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(crate) fn check(path: &Path, description: &str) -> Result<()> {
    let root = fs::metadata("/")?;
    if root.uid() != 0 || root.mode() & 0o022 != 0 {
        return Err(format!("untrusted {description} directory: /").into());
    }
    let mut pending = path.to_path_buf();
    // Check each link target before following it. Canonicalizing up front would lose intermediate directories.
    'resolve: for _ in 0..=40 {
        let mut current = PathBuf::from("/");
        let mut components = pending.strip_prefix("/")?.components();
        while let Some(component) = components.next() {
            current.push(component);
            let info = fs::symlink_metadata(&current)?;
            let is_link = info.file_type().is_symlink();
            if info.uid() != 0 || (!is_link && info.mode() & 0o022 != 0) {
                return Err(format!(
                    "untrusted {description}{}: {}",
                    if info.is_dir() { " directory" } else { "" },
                    current.display()
                )
                .into());
            }
            if is_link {
                let target = fs::read_link(&current)?;
                current.pop();
                pending = current.join(target).join(components.as_path());
                continue 'resolve;
            }
        }
        return Ok(());
    }
    Err(format!("too many symlinks in {description}: {}", path.display()).into())
}
