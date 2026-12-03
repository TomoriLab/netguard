use super::{FILENAME, NOFOLLOW, Settings, Target, fd_path};
use crate::Result;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::linux_open::NONBLOCK;
// Bound reads of foreign drop-ins before deciding whether NetGuard owns their contents.
const MAX_FILE_BYTES: u64 = 2048;
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(PartialEq, Eq)]
pub(super) struct Record {
    pub(super) settings: Settings,
    pub(super) mode: u32,
    dev: u64,
    ino: u64,
}

pub(super) fn read(dir: &File, target: &Target) -> Result<Option<Record>> {
    let path = fd_path(dir).join(FILENAME);
    let info = match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if !info.is_file()
        || info.uid() != dir.metadata()?.uid()
        || info.nlink() != 1
        || info.mode() & 0o7022 != 0
    {
        return Err(format!(
            "refusing untrusted or linked {FILENAME} for {}",
            target.unit()
        )
        .into());
    }
    let file = File::options()
        .read(true)
        .custom_flags(NOFOLLOW | NONBLOCK)
        .open(&path)?;
    let actual = file.metadata()?;
    if actual.dev() != info.dev()
        || actual.ino() != info.ino()
        || actual.nlink() != 1
        || actual.mode() != info.mode()
        || actual.uid() != info.uid()
    {
        return Err(format!("{FILENAME} changed during inspection").into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(format!("refusing oversized {FILENAME} for {}", target.unit()).into());
    }
    let text =
        std::str::from_utf8(&bytes).map_err(|_| format!("unexpected encoding in {FILENAME}"))?;
    Ok(Some(Record {
        settings: Settings::parse(target, text)?,
        mode: actual.mode() & 0o777,
        dev: actual.dev(),
        ino: actual.ino(),
    }))
}

struct StagedFile {
    path: PathBuf,
    file: File,
}

impl StagedFile {
    fn new(dir: &File, text: &str, mode: u32) -> Result<Self> {
        loop {
            let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = fd_path(dir).join(format!(".netguard-{}-{id}.tmp", std::process::id()));
            let file = match File::options()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
            {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                result => result?,
            };
            let mut staged = Self { path, file };
            staged.file.write_all(text.as_bytes())?;
            staged
                .file
                .set_permissions(fs::Permissions::from_mode(mode))?;
            staged.file.sync_all()?;
            return Ok(staged);
        }
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(super) fn publish(
    dir: &File,
    target: &Target,
    expected: Option<&Record>,
    next: Option<&Settings>,
    mode: u32,
) -> Result<Option<Record>> {
    let path = fd_path(dir).join(FILENAME);
    let staged = next
        .map(|s| StagedFile::new(dir, &s.render(target), mode))
        .transpose()?;
    if expected != read(dir, target)?.as_ref() {
        return Err(format!(
            "{FILENAME} changed during the operation; retry after inspecting the instance"
        )
        .into());
    }
    let (Some(staged), Some(settings)) = (staged, next) else {
        fs::remove_file(path)?;
        return Ok(None);
    };
    let metadata = staged.file.metadata()?;
    if expected.is_some() {
        fs::rename(&staged.path, &path)?;
    } else {
        // Publishing a complete inode with link(2) is atomic and cannot overwrite another file.
        fs::hard_link(&staged.path, &path)?;
    }
    Ok(Some(Record {
        settings: settings.clone(),
        mode,
        dev: metadata.dev(),
        ino: metadata.ino(),
    }))
}
