//! Obtain a conservative space estimate without a mount or per-file stat.
//! All failures here select the exact mounted-tree check before partitioning.
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

pub(super) fn estimate(path: &Path) -> Option<u64> {
    // SquashFS 4 superblock starts with the magic and little-endian inode
    // count. A complete listing must contain at least this many records.
    let mut header = [0; 8];
    File::open(path).ok()?.read_exact(&mut header).ok()?;
    let (magic, count) = header.split_first_chunk::<4>()?;
    let inodes = u32::from_le_bytes(count.try_into().ok()?);
    if magic != b"hsqs" || inodes == 0 {
        return None;
    }
    let mut child = Command::new("unsquashfs")
        .env("LC_ALL", "C")
        .args([
            "-lln",
            "-strict-errors",
            "-no-progress",
            "-UTC",
            "-processors",
            "1",
            "-mem",
            "16M",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let size = child
        .stdout
        .take()
        .and_then(|out| listing(BufReader::new(out), inodes));
    if size.is_none() {
        let _ = child.kill();
    }
    if child.wait().ok()?.success() {
        size
    } else {
        None
    }
}

fn listing(mut rows: impl BufRead, inodes: u32) -> Option<u64> {
    let mut line = Vec::new();
    let mut entries = 0u64;
    let mut bytes = 0u64;
    loop {
        line.clear();
        if rows
            .by_ref()
            .take(16384)
            .read_until(b'\n', &mut line)
            .ok()?
            == 0
        {
            break;
        }
        let row = line.strip_suffix(b"\n")?;
        // Numeric uid/gid form has fixed fields before the path. Do not
        // interpret file names, symlink destinations or device numbers.
        let mut fields = row.split(u8::is_ascii_whitespace).filter(|s| !s.is_empty());
        let mode = fields.next()?;
        let owner = fields.next()?;
        let length = std::str::from_utf8(fields.next()?)
            .ok()?
            .parse::<u64>()
            .ok()?;
        let date = fields.next()?;
        let time = fields.next()?;
        let name = fields.next()?;
        if mode.len() != 10
            || !matches!(mode[0], b'd' | b'-' | b'l')
            || !owner.contains(&b'/')
            || date.len() != 10
            || time.len() != 5
            || (entries == 0 && (mode[0] != b'd' || name != b"squashfs-root"))
            || (entries != 0 && !name.starts_with(b"squashfs-root/"))
        {
            return None;
        }
        bytes = bytes.checked_add(length.checked_next_multiple_of(4096)?)?;
        entries += 1;
    }
    (entries >= u64::from(inodes) && bytes > 0).then_some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROOT: &str = "drwxr-xr-x 0/0  204 2026-12-28 08:08 squashfs-root\n";
    const FILE: &str = "-rw-r--r-- 0/0 4687 2026-12-28 08:07 squashfs-root/a file\n";

    #[test]
    fn counts_all_names_and_rounds_up_to_blocks() {
        let data = format!(
            "{ROOT}{FILE}{FILE}lrwxrwxrwx 1/2 7 2026-12-28 08:07 squashfs-root/link -> a file\n"
        );
        assert_eq!(listing(data.as_bytes(), 3), Some(6 * 4096));
    }

    #[test]
    fn falls_back_on_partial_ambiguous_or_overflowing_output() {
        assert_eq!(listing(ROOT.as_bytes(), 2), None);
        assert_eq!(listing(FILE.as_bytes(), 1), None);
        for bad in [
            FILE.replace("4687", "18446744073709551615"),
            FILE.replace("4687", "unknown"),
            FILE.replacen('-', "b", 1),
            FILE.replace("a file", "a\nfile"),
            FILE.replace("a file", &"x".repeat(20000)),
            FILE.trim_end().to_owned(),
        ] {
            assert_eq!(listing(format!("{ROOT}{bad}").as_bytes(), 2), None);
        }
    }
}
