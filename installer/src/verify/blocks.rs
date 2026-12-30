//! The console contains ordered SHA-256 digests of the entire packed file.
//! Validate independent ranges concurrently before authorizing any writes.
use super::Progress;
use anyhow::{Context, Result, anyhow, ensure};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::Weak;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const BLOCK: usize = 8 * 1024 * 1024;

pub(super) fn check(
    file: &File,
    total: u64,
    hashes: &[u8],
    observer: Weak<Progress>,
) -> Result<()> {
    let count = usize::try_from(total.div_ceil(BLOCK as u64))?;
    ensure!(
        count > 0 && hashes.len() == count * 32,
        "Invalid desktop block checksums."
    );
    let next = AtomicUsize::new(0);
    let worker = || -> Result<()> {
        let mut buffer = vec![0; BLOCK];
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            if index >= count {
                return Ok(());
            }
            ensure!(observer.strong_count() > 0, "Image verification cancelled.");
            let offset = index as u64 * BLOCK as u64;
            let len = (total - offset).min(BLOCK as u64) as usize;
            file.read_exact_at(&mut buffer[..len], offset)
                .context("Cannot read the desktop image.")?;
            let actual = Sha256::digest(&buffer[..len]);
            ensure!(
                actual[..] == hashes[index * 32..(index + 1) * 32],
                "Desktop image checksum does not match."
            );
            observer
                .upgrade()
                .context("Image verification cancelled.")?
                .checked
                .fetch_add(len as u64, Ordering::Release);
        }
    };
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..count.min(4) {
            handles.push(thread::Builder::new().spawn_scoped(scope, || {
                let result = worker();
                if result.is_err() {
                    next.store(count, Ordering::Relaxed);
                }
                result
            })?);
        }
        for handle in handles {
            handle
                .join()
                .map_err(|_| anyhow!("Verification worker stopped."))??;
        }
        Ok(())
    })
}
