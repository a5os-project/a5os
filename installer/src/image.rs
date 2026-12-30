//! Restore a previously verified desktop image using bounded parallel I/O.
mod format;
use anyhow::{Result, anyhow, ensure};
use format::{CHUNK, MAGIC, MAX_CHUNKS, TAG, check_ext4};
use rustix::fs::{FallocateFlags, fallocate};
use rustix::io::Errno;
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;

// One deployment per installer process. The UI samples completed bytes,
// including zero ranges, without touching the unmounted root partition.
static WRITTEN: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

pub fn progress() -> Option<(u64, u64)> {
    let total = TOTAL.load(Ordering::Acquire);
    (total > 0).then(|| (WRITTEN.load(Ordering::Relaxed), total))
}

#[derive(Debug)]
pub struct Image {
    file: File,
    chunks: Vec<(u64, usize)>,
}

impl Image {
    pub fn open(file: File) -> Result<Self> {
        let bytes = file.metadata()?.len();
        let mut header = [0u8; 16];
        file.read_exact_at(&mut header, 0)?;
        ensure!(
            header[..4] == MAGIC.to_le_bytes() && header[8..] == TAG,
            "Unknown desktop image"
        );
        let index = u32::from_le_bytes(header[4..8].try_into()?) as usize;
        ensure!(
            (12..=8 + 4 * MAX_CHUNKS).contains(&index) && index.is_multiple_of(4),
            "Invalid image index"
        );
        let mut info = vec![0u8; index - 8];
        file.read_exact_at(&mut info, 16)?;
        let mut offset = index as u64 + 8;
        let mut chunks = Vec::with_capacity(info.len() / 4);
        for size in info.chunks_exact(4) {
            let size = u32::from_le_bytes(size.try_into()?) as usize;
            ensure!(
                (1..=zstd::zstd_safe::compress_bound(CHUNK)).contains(&size),
                "Invalid compressed block size"
            );
            chunks.push((offset, size));
            offset += size as u64;
        }
        ensure!(offset == bytes, "Incomplete desktop image");
        let image = Self { file, chunks };
        let (offset, len) = image.chunks[0];
        let mut frame = vec![0; len];
        image.file.read_exact_at(&mut frame, offset)?;
        let first = zstd::bulk::decompress(&frame, CHUNK)?;
        ensure!(first.len() == CHUNK, "Short first desktop block");
        check_ext4(&first, image.size())?;
        Ok(image)
    }

    pub fn size(&self) -> u64 {
        (self.chunks.len() * CHUNK) as u64
    }

    /// Call with the exclusive destination partition descriptor. The
    /// caller checks its capacity and identity before invoking this method.
    pub fn restore(&self, out: &File, threads: usize) -> Result<()> {
        WRITTEN.store(0, Ordering::Relaxed);
        TOTAL.store(self.size(), Ordering::Release);
        let next = AtomicUsize::new(0);
        let _ = rustix::fs::fadvise(&self.file, 0, None, rustix::fs::Advice::Sequential);
        thread::scope(|scope| -> Result<()> {
            let mut workers = Vec::new();
            for _ in 0..threads.clamp(1, 12) {
                workers.push(thread::Builder::new().spawn_scoped(scope, || {
                    let result = self.worker(out, &next);
                    if result.is_err() {
                        next.store(self.chunks.len(), Ordering::Relaxed);
                    }
                    result
                })?);
            }
            for worker in workers {
                worker
                    .join()
                    .map_err(|_| anyhow!("Image worker stopped"))??;
            }
            Ok(())
        })?;
        out.sync_all()?;
        Ok(())
    }

    fn worker(&self, out: &File, next: &AtomicUsize) -> Result<()> {
        let mut decoder = zstd::bulk::Decompressor::new()?;
        let mut input = vec![0; zstd::zstd_safe::compress_bound(CHUNK)];
        let mut storage = vec![0u8; CHUNK + 4095];
        let aligned = storage.as_ptr().align_offset(4096);
        let data = &mut storage[aligned..aligned + CHUNK];
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(&(offset, len)) = self.chunks.get(at) else {
                break;
            };
            self.file.read_exact_at(&mut input[..len], offset)?;
            ensure!(
                decoder.decompress_to_buffer(&input[..len], data)? == CHUNK,
                "Incomplete desktop block"
            );
            let position = (at * CHUNK) as u64;
            write_block(out, position, data, || {
                fallocate(
                    out,
                    FallocateFlags::ZERO_RANGE | FallocateFlags::KEEP_SIZE,
                    position,
                    CHUNK as u64,
                )
            })?;
            WRITTEN.fetch_add(CHUNK as u64, Ordering::Relaxed);
        }
        Ok(())
    }
}

// Even an all-zero frame can contain allocated file data or metadata. A
// successful ZERO_RANGE guarantees zero reads on previously used media.
// Unsupported devices get a normal aligned write. Propagate actual I/O errors.
fn write_block(
    out: &File,
    position: u64,
    data: &[u8],
    zero_range: impl FnOnce() -> rustix::io::Result<()>,
) -> std::io::Result<()> {
    const ZERO_PAGE: [u8; 4096] = [0; 4096];
    if data.chunks(ZERO_PAGE.len()).all(|page| page == ZERO_PAGE) {
        match zero_range() {
            Ok(()) => return Ok(()),
            Err(Errno::NOTSUP | Errno::INVAL | Errno::NOSYS | Errno::NOTTY) => {}
            Err(error) => return Err(error.into()),
        }
    }
    out.write_all_at(data, position)
}

#[cfg(test)]
mod tests;
