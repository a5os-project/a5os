//! Check the read-only installation image while the wizard collects answers.
mod blocks;
mod size;

use crate::{
    backend::{PACKED, PREFLIGHT},
    image::Image,
};
use anyhow::{Context, Result, anyhow, ensure};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::fs::{File, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

#[derive(Default)]
struct Progress {
    checked: AtomicU64,
    total: AtomicU64,
}

pub struct Verification {
    progress: Arc<Progress>,
    worker: Receiver<Result<Verified>>,
    verified: Option<Verified>,
}

#[derive(Debug)]
pub enum Payload {
    Squashfs(Option<u64>),
    Packed(Image),
}

struct Verified {
    media: Media,
    size: Option<u64>,
}

pub fn start(path: &'static str) -> Result<Verification> {
    Verification::spawn(path.into())
}

impl Verification {
    fn spawn(path: PathBuf) -> Result<Self> {
        let progress = Arc::new(Progress::default());
        let observer = Arc::downgrade(&progress);
        let (send, receive) = mpsc::channel();
        thread::Builder::new()
            .name("verify-image".into())
            .spawn(move || {
                let result = verify(path, observer.clone()).and_then(|media| {
                    observer
                        .upgrade()
                        .context("Image verification cancelled.")?;
                    let size = size::estimate(&media.image.path);
                    Ok(Verified { media, size })
                });
                let _ = send.send(result);
            })
            .context("Cannot start image verification.")?;
        Ok(Self {
            progress,
            worker: receive,
            verified: None,
        })
    }

    /// Bytes hashed and total image size. Only finish() can authorize use.
    pub fn progress(&self) -> (u64, u64) {
        (
            self.progress.checked.load(Ordering::Acquire),
            self.progress.total.load(Ordering::Relaxed),
        )
    }

    /// Collect a finished check during setup without blocking on input. Keep
    /// the descriptors pinned and revalidate them after confirmation.
    pub fn ready(&mut self, timeout: Duration) -> Result<bool> {
        if self.verified.is_none() {
            match self.worker.recv_timeout(timeout) {
                Ok(result) => self.verified = Some(result?),
                Err(RecvTimeoutError::Timeout) => return Ok(false),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(anyhow!("Image verification stopped."));
                }
            }
        }
        Ok(true)
    }

    pub fn finish(self) -> Result<Payload> {
        let Verified { media, size } =
            self.verified.context("Image verification is incomplete.")?;
        media.check()?;
        if media.image.path == std::path::Path::new(PACKED) {
            Ok(Payload::Packed(Image::open(media.image.file)?))
        } else {
            Ok(Payload::Squashfs(size))
        }
    }
}

// Keep both descriptors open through confirmation. Compare their original
// identities with the open files and their names on the current medium.
struct Input {
    path: PathBuf,
    file: File,
    original: Metadata,
}

impl Input {
    fn open(path: PathBuf) -> Result<Self> {
        let original = path.symlink_metadata()?;
        ensure!(
            original.is_file() && original.len() > 0,
            "Invalid installer file."
        );
        let file = File::open(&path)?;
        let input = Self {
            path,
            file,
            original,
        };
        input.check()?;
        Ok(input)
    }

    fn check(&self) -> Result<()> {
        let old = &self.original;
        for now in [self.file.metadata()?, self.path.symlink_metadata()?] {
            ensure!(
                now.is_file()
                    && old.dev() == now.dev()
                    && old.ino() == now.ino()
                    && old.len() == now.len()
                    && old.mtime() == now.mtime()
                    && old.mtime_nsec() == now.mtime_nsec()
                    && old.ctime() == now.ctime()
                    && old.ctime_nsec() == now.ctime_nsec(),
                "The installation media changed."
            );
        }
        Ok(())
    }
}

struct Media {
    image: Input,
    checksum: Input,
}

impl Media {
    fn check(&self) -> Result<()> {
        self.image
            .check()
            .context("Desktop image changed or unavailable.")?;
        self.checksum
            .check()
            .context("Desktop checksum changed or unavailable.")
    }
}

fn verify(path: PathBuf, observer: Weak<Progress>) -> Result<Media> {
    // The wizard owns the only lasting strong reference. Dropping it detaches
    // the worker immediately and stops hashing at the next block boundary.
    let progress = || observer.upgrade().context("Image verification cancelled.");
    progress()?;
    let mut checksum_path = path.clone();
    checksum_path.add_extension("sha256");
    let mut media = Media {
        image: Input::open(path.clone()).context("Cannot open the desktop image.")?,
        checksum: Input::open(checksum_path).context("Cannot open the desktop checksum.")?,
    };
    let mut expected = String::new();
    let n = (&media.checksum.file)
        .take(256)
        .read_to_string(&mut expected)
        .context("Cannot read the desktop checksum.")?;
    let expected = expected.trim();
    ensure!(
        n as u64 == media.checksum.original.len()
            && expected.len() == 64
            && expected
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "Invalid desktop image checksum."
    );

    let total = media.image.original.len();
    progress()?.total.store(total, Ordering::Relaxed);
    if path == std::path::Path::new(PACKED) {
        let pinned = std::fs::read_to_string(format!("{PREFLIGHT}/sha256"))?;
        ensure!(
            pinned.trim() == expected,
            "Desktop does not match the installer console."
        );
        let hashes = std::fs::read(format!("{PREFLIGHT}/blocks.sha256"))?;
        blocks::check(&media.image.file, total, &hashes, observer)?;
        media.check()?;
        return Ok(media);
    }
    // Let Linux queue larger sequential reads ahead of the SHA-256 pass.
    let _ = rustix::fs::fadvise(&media.image.file, 0, None, rustix::fs::Advice::Sequential);
    let mut checked = 0;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];
    while checked < total {
        let len = (total - checked).min(buffer.len() as u64) as usize;
        media
            .image
            .file
            .read_exact(&mut buffer[..len])
            .context("Cannot read the desktop image.")?;
        // Overlap ISO reads with hashing, keeping requests in file order.
        let next = checked + len as u64;
        if next < total {
            let _ = rustix::fs::fadvise(
                &media.image.file,
                next,
                std::num::NonZeroU64::new(buffer.len() as u64),
                rustix::fs::Advice::WillNeed,
            );
        }
        hash.update(&buffer[..len]);
        checked = next;
        progress()?.checked.store(checked, Ordering::Release);
    }
    let mut actual = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(actual, "{byte:02x}")?;
    }
    ensure!(actual == expected, "Desktop image checksum does not match.");
    media.check()?;
    Ok(media)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n";

    struct Fixture {
        dir: PathBuf,
        image: PathBuf,
        checksum: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("a5os-verify-{}", getrandom::u64().unwrap()));
            fs::create_dir(&dir).unwrap();
            let image = dir.join("a5os.squashfs");
            let checksum = dir.join("a5os.squashfs.sha256");
            fs::write(&image, b"abc").unwrap();
            fs::write(&checksum, ABC).unwrap();
            Self {
                dir,
                image,
                checksum,
            }
        }

        fn start(&self) -> Verification {
            Verification::spawn(self.image.clone()).unwrap()
        }

        fn completed(&self) -> Verification {
            let mut v = self.start();
            assert!(v.ready(Duration::from_secs(5)).unwrap());
            assert!(v.ready(Duration::ZERO).unwrap());
            v
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.dir).unwrap();
        }
    }

    #[test]
    fn hashes_a_partial_final_block_and_reports_exact_progress() {
        let f = Fixture::new();
        let size = 1024 * 1024 + 3;
        fs::write(&f.image, vec![b'x'; size]).unwrap();
        fs::write(
            &f.checksum,
            "dfc9339ad63a4fa659f7a3566b1d59f4604a724dc93042b2bc8121800f8340e2\n",
        )
        .unwrap();
        let v = f.completed();
        assert_eq!(v.progress(), (size as u64, size as u64));
        assert!(matches!(v.finish().unwrap(), Payload::Squashfs(None)));
    }

    #[test]
    fn rejects_corruption_missing_or_malformed_checksums_and_symlinks() {
        let f = Fixture::new();
        f.completed().finish().unwrap();
        fs::write(&f.image, b"abc!").unwrap();
        assert!(
            f.start()
                .ready(Duration::from_secs(5))
                .unwrap_err()
                .to_string()
                .contains("does not match")
        );
        fs::write(&f.image, b"abc").unwrap();
        for bad in [
            format!("{ABC}another"),
            "f".repeat(63),
            format!("{ABC}{}", " ".repeat(512)),
        ] {
            fs::write(&f.checksum, bad).unwrap();
            assert!(f.start().ready(Duration::from_secs(5)).is_err());
        }
        fs::remove_file(&f.checksum).unwrap();
        assert!(f.start().ready(Duration::from_secs(5)).is_err());
        fs::write(f.dir.join("digest"), ABC).unwrap();
        symlink("digest", &f.checksum).unwrap();
        assert!(f.start().ready(Duration::from_secs(5)).is_err());
    }

    #[test]
    fn rechecks_both_files_after_wizard_input() {
        let f = Fixture::new();
        for path in [&f.image, &f.checksum] {
            let v = f.completed();
            let bytes = fs::read(path).unwrap();
            fs::remove_file(path).unwrap();
            fs::write(path, bytes).unwrap();
            assert!(v.finish().is_err());
        }
        let v = f.completed();
        fs::write(&f.image, b"xyz").unwrap();
        File::options()
            .write(true)
            .open(&f.image)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        assert!(v.finish().is_err());
        fs::write(&f.image, b"abc").unwrap();
        let v = f.completed();
        fs::remove_file(&f.checksum).unwrap();
        assert!(v.finish().is_err());
    }

    #[test]
    fn packed_checks_cover_order_tail_corruption_and_cancellation() {
        let f = Fixture::new();
        let data = vec![1; 8 * 1024 * 1024];
        let tail = b"last";
        let length = (data.len() + tail.len()) as u64;
        let mut hashes = Sha256::digest(&data).to_vec();
        hashes.extend_from_slice(&Sha256::digest(tail));
        fs::write(&f.image, [data.as_slice(), tail].concat()).unwrap();
        let file = File::open(&f.image).unwrap();
        let progress = Arc::new(Progress::default());
        let check = |hashes: &[u8]| blocks::check(&file, length, hashes, Arc::downgrade(&progress));
        check(&hashes).unwrap();
        assert_eq!(progress.checked.load(Ordering::Acquire), length);
        assert!(check(&hashes[..32]).is_err());
        assert!(blocks::check(&file, length, &hashes, Weak::new()).is_err());
        hashes.rotate_left(32);
        assert!(check(&hashes).is_err());
        hashes.rotate_left(32);
        hashes[63] ^= 1;
        assert!(check(&hashes).is_err());
        hashes[63] ^= 1;
        fs::write(&f.image, &data).unwrap();
        assert!(check(&hashes).is_err());
    }

    #[test]
    fn abandoned_check_cannot_succeed() {
        let f = Fixture::new();
        let result = verify(f.image.clone(), Weak::new());
        assert!(result.err().unwrap().to_string().contains("cancelled"));
    }
}
