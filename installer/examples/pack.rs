//! Build a seekable Btrfs payload from a private, unmounted regular file.
#[path = "../src/image/format.rs"]
mod format;
use anyhow::{Result, ensure};
use format::{CHECKED, CHUNK, MAGIC, MAX_CHUNKS, TAG, check_btrfs};
use std::fs::File;
use std::io::Write;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::{sync::mpsc, thread};

fn pack(src: &File, mut dest: File) -> Result<()> {
    let size = usize::try_from(src.metadata()?.len())?;
    let count = size / CHUNK;
    ensure!(
        size.is_multiple_of(CHUNK) && (1..=MAX_CHUNKS).contains(&count),
        "Expected whole 2 MiB blocks, up to 30 GiB"
    );
    let mut first = vec![0; CHECKED];
    src.read_exact_at(&mut first, 0)?;
    check_btrfs(&first, size as u64)?;
    let mut index = vec![0; 4 * count];
    dest.write_all(&MAGIC.to_le_bytes())?;
    dest.write_all(&((index.len() + TAG.len()) as u32).to_le_bytes())?;
    dest.write_all(&TAG)?;
    dest.write_all(&index)?;
    // Bound the queue, and collect frames in their original order so the
    // output is independent of the number and speed of the workers.
    let threads = thread::available_parallelism()?.get().min(12);
    thread::scope(|scope| -> Result<()> {
        let mut inputs = Vec::new();
        for start in 0..threads {
            let (send, recv) = mpsc::sync_channel(2);
            inputs.push(recv);
            scope.spawn(move || {
                let compress = || -> Result<()> {
                    let mut compressor = zstd::bulk::Compressor::new(3)?;
                    compressor.include_checksum(true)?;
                    let mut data = vec![0; CHUNK];
                    for i in (start..count).step_by(threads) {
                        src.read_exact_at(&mut data, (i * CHUNK) as u64)?;
                        if send.send(Ok(compressor.compress(&data)?)).is_err() {
                            break;
                        }
                    }
                    Ok(())
                };
                if let Err(error) = compress() {
                    let _ = send.send(Err(error));
                }
            });
        }
        for (i, entry) in index.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let data = inputs[i % threads].recv()??;
            entry.copy_from_slice(&(data.len() as u32).to_le_bytes());
            dest.write_all(&data)?;
        }
        Ok(())
    })?;
    dest.write_all_at(&index, 16)?;
    dest.sync_all()?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    ensure!(args.len() == 3, "Usage: pack DESKTOP.btrfs DESKTOP.zst");
    let src = File::open(&args[1])?;
    ensure!(
        src.metadata()?.is_file(),
        "Expected an unmounted image file"
    );
    let dest = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&args[2])?;
    pack(&src, dest)
}
