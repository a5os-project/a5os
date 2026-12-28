//! Check the read-only installation image while the wizard collects answers.
use anyhow::{Context, Result, anyhow, ensure};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};

#[derive(Default)]
struct Progress {
    checked: AtomicU64,
    total: AtomicU64,
}

pub struct Verification {
    progress: Arc<Progress>,
    worker: io::Result<JoinHandle<Result<(Media, u64)>>>,
}

pub fn start(path: &'static str, measure: fn() -> Result<u64>) -> Verification {
    Verification::spawn(path.into(), measure)
}

impl Verification {
    fn spawn(path: PathBuf, measure: fn() -> Result<u64>) -> Self {
        let progress = Arc::new(Progress::default());
        let observer = Arc::downgrade(&progress);
        let worker = thread::Builder::new()
            .name("verify-image".into())
            .spawn(move || {
                let media = verify(path, observer.clone())?;
                observer
                    .upgrade()
                    .context("Image verification cancelled.")?;
                let size = measure()?;
                Ok((media, size))
            });
        Self { progress, worker }
    }

    /// Bytes hashed and total image size. Only finish() can authorize use.
    pub fn progress(&self) -> (u64, u64) {
        (
            self.progress.checked.load(Ordering::Acquire),
            self.progress.total.load(Ordering::Relaxed),
        )
    }

    pub fn is_finished(&self) -> bool {
        match &self.worker {
            Ok(worker) => worker.is_finished(),
            Err(_) => true,
        }
    }

    pub fn finish(self) -> Result<u64> {
        let (media, size) = self
            .worker
            .context("Cannot start image verification.")?
            .join()
            .map_err(|_| anyhow!("Image verification stopped."))??;
        media.check()?;
        Ok(size)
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
        image: Input::open(path).context("Cannot open the desktop image.")?,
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
        hash.update(&buffer[..len]);
        checked += len as u64;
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
    use std::time::{Duration, Instant};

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
            Verification::spawn(self.image.clone(), || Ok(42))
        }

        fn completed(&self) -> Verification {
            let v = self.start();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !v.is_finished() {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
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
        assert_eq!(v.finish().unwrap(), 42);
    }

    #[test]
    fn rejects_corruption_missing_or_malformed_checksums_and_symlinks() {
        let f = Fixture::new();
        f.start().finish().unwrap();
        fs::write(&f.image, b"abc!").unwrap();
        assert!(
            f.start()
                .finish()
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
            assert!(f.start().finish().is_err());
        }
        fs::remove_file(&f.checksum).unwrap();
        assert!(f.start().finish().is_err());
        fs::write(f.dir.join("digest"), ABC).unwrap();
        symlink("digest", &f.checksum).unwrap();
        assert!(f.start().finish().is_err());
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
    fn measure_only_verified_bytes_and_propagate_size_failures() {
        let f = Fixture::new();
        let err = Verification::spawn(f.image.clone(), || anyhow::bail!("size failed"));
        assert_eq!(err.finish().unwrap_err().to_string(), "size failed");
        fs::write(&f.image, b"wrong").unwrap();
        let v = Verification::spawn(f.image.clone(), || panic!("unverified image mounted"));
        assert!(
            v.finish()
                .unwrap_err()
                .to_string()
                .contains("checksum does not match")
        );
    }

    #[test]
    fn abandoned_check_cannot_succeed() {
        let f = Fixture::new();
        let result = verify(f.image.clone(), Weak::new());
        assert!(result.err().unwrap().to_string().contains("cancelled"));
    }
}
