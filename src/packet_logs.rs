use crate::Result;
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};

const DEFAULT_LINES: usize = 50;
const MAX_LINES: usize = 1000;
// Linux uses major 1, minor 11 for the printk device.
const KMSG_DEVICE: u64 = (1 << 8) | 11;
const O_NONBLOCK: i32 = 0o4000;
const F_SETFL: i32 = 4;

unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, ...) -> i32;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Direction {
    In,
    Out,
}

struct Options {
    direction: Option<Direction>,
    lines: usize,
    follow: bool,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self> {
        let mut direction = None;
        let mut lines = None;
        let mut follow = false;
        let mut args = args.iter().map(String::as_str);
        while let Some(arg) = args.next() {
            match arg {
                "--direction" if direction.is_none() => {
                    direction = Some(match args.next() {
                        Some("in") => Direction::In,
                        Some("out") => Direction::Out,
                        _ => return Err("--direction must be in or out".into()),
                    });
                }
                "--lines" if lines.is_none() => {
                    lines = Some(
                        args.next()
                            .and_then(|s| s.parse::<usize>().ok().filter(|&n| n <= MAX_LINES))
                            .ok_or_else(|| format!("--lines must be between 0 and {MAX_LINES}"))?,
                    );
                }
                "--follow" if !follow => follow = true,
                _ => return Err(format!("unknown or repeated logs option: {arg}").into()),
            }
        }
        Ok(Self {
            direction,
            lines: lines.unwrap_or(DEFAULT_LINES),
            follow,
        })
    }
}

fn packet(record: &[u8], direction: Option<Direction>) -> Option<String> {
    let line = std::str::from_utf8(record.split(|&b| b == b'\n').next()?).ok()?;
    let (header, message) = line.split_once(';')?;
    let mut fields = header.split(',');
    let priority: u32 = fields.next()?.parse().ok()?;
    if priority > 7 {
        return None;
    }
    let timestamp: u64 = fields.nth(1)?.parse().ok()?;
    let actual = if message.starts_with("[NETGUARD DROP IN] ") {
        Direction::In
    } else if message.starts_with("[NETGUARD DROP OUT] ") {
        Direction::Out
    } else {
        return None;
    };
    if direction.is_some_and(|wanted| wanted != actual) {
        return None;
    }
    Some(format!(
        "[{}.{:06}] {message}",
        timestamp / 1_000_000,
        timestamp % 1_000_000
    ))
}

fn open_ring() -> Result<File> {
    let device = OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK)
        .open("/dev/kmsg")
        .map_err(|e| format!("cannot read /dev/kmsg: {e} (requires host kernel log access)"))?;
    let info = device.metadata()?;
    if !info.file_type().is_char_device() || info.rdev() != KMSG_DEVICE {
        return Err("/dev/kmsg is not the Linux kernel log device".into());
    }
    Ok(device)
}

fn next_record(device: &mut File, buffer: &mut [u8]) -> Result<Option<usize>> {
    loop {
        match device.read(buffer) {
            Ok(0) => return Err("unexpected end of kernel log".into()),
            Ok(n) => return Ok(Some(n)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                // The kernel moves this reader to the oldest surviving record on overrun.
                eprintln!("netguard: kernel log overran; some records were lost");
            }
            Err(e) => return Err(format!("cannot read kernel log: {e}").into()),
        }
    }
}

pub(crate) fn run(args: &[String]) -> Result<()> {
    let options = Options::parse(args)?;
    let mut device = open_ring()?;
    let mut buffer = vec![0; 65536];
    let mut output = io::stdout().lock();
    if options.lines == 0 {
        device.seek(SeekFrom::End(0))?;
    } else {
        let mut recent = VecDeque::with_capacity(options.lines);
        while let Some(n) = next_record(&mut device, &mut buffer)? {
            if let Some(line) = packet(&buffer[..n], options.direction) {
                if recent.len() == options.lines {
                    recent.pop_front();
                }
                recent.push_back(line);
            }
        }
        if recent.is_empty() {
            eprintln!("No matching NetGuard drop records in the kernel ring buffer.");
        }
        for line in recent {
            writeln!(output, "{line}")?;
        }
        output.flush()?;
    }
    if options.follow {
        // Keep the snapshot cursor so records arriving between the two phases are delivered once.
        if unsafe { fcntl(device.as_raw_fd(), F_SETFL, 0) } == -1 {
            return Err(io::Error::last_os_error().into());
        }
        while let Some(n) = next_record(&mut device, &mut buffer)? {
            if let Some(line) = packet(&buffer[..n], options.direction) {
                writeln!(output, "{line}")?;
                output.flush()?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/packet_logs.rs"]
mod tests;
