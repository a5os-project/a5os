use super::format::{CHECKED, SUPERBLOCK};
use super::*;
use std::io::Write;

fn scratch() -> File {
    let path = std::env::temp_dir().join(format!("a5os-blocks-{}", getrandom::u64().unwrap()));
    let file = File::options()
        .create_new(true)
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    std::fs::remove_file(path).unwrap();
    file
}

fn archive(first: &[u8], last: &[u8]) -> File {
    let mut file = scratch();
    let mut compressor = zstd::bulk::Compressor::new(1).unwrap();
    compressor.include_checksum(true).unwrap();
    let first = compressor.compress(first).unwrap();
    let last = compressor.compress(last).unwrap();
    file.write_all(&MAGIC.to_le_bytes()).unwrap();
    file.write_all(&16_u32.to_le_bytes()).unwrap();
    file.write_all(&TAG).unwrap();
    for frame in [&first, &last] {
        file.write_all(&(frame.len() as u32).to_le_bytes()).unwrap();
    }
    file.write_all(&first).unwrap();
    file.write_all(&last).unwrap();
    file
}

fn first_block() -> Vec<u8> {
    let mut block = vec![0; CHUNK];
    let sb = &mut block[SUPERBLOCK..CHECKED];
    let size = (2 * CHUNK as u64).to_le_bytes();
    let mut set = |at: usize, value: &[u8]| sb[at..at + value.len()].copy_from_slice(value);
    set(0x30, &(SUPERBLOCK as u64).to_le_bytes());
    set(0x38, &[1]);
    set(0x40, b"_BHRfS_M");
    set(0x70, &size);
    set(0x88, &[1]);
    set(0x90, &4096_u32.to_le_bytes());
    set(0x94, &16384_u32.to_le_bytes());
    set(0xb4, &[0x0b]);
    set(0xbc, &[0x71, 0x03]);
    set(0xd1, &size);
    block
}

#[test]
fn restores_all_blocks_in_order_including_zeroes() {
    let mut expected = first_block();
    let last = vec![0; CHUNK];
    let image = Image::open(archive(&expected, &last)).unwrap();
    expected.extend(last);
    assert_eq!(image.size(), expected.len() as u64);
    let output = scratch();
    let mut actual = vec![123; expected.len()];
    output.write_all_at(&actual, 0).unwrap();
    image.restore(&output, 2).unwrap();
    output.read_exact_at(&mut actual, 0).unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn rejects_bad_index_and_mismatched_superblock_before_writing() {
    let first = first_block();
    for (offset, value) in [(0, 0), (4, u32::MAX), (8, 0), (16, 0), (20, 1)] {
        let file = archive(&first, &first);
        file.write_all_at(&value.to_le_bytes(), offset).unwrap();
        assert!(Image::open(file).is_err());
    }
    let changes: [(usize, u8, &str); 15] = [
        (0x30, 1, "another copy of the superblock"),
        (0x38, 0, "not written completely"),
        (0x3c, 0x01, "a seed device"),
        (0x3c, 0x10, "an unfinished change of UUID"),
        (0x40, b'!', "the signature of an interrupted mkfs"),
        (0x60, 1, "a log to replay"),
        (0x72, 1, "a size of its own"),
        (0x88, 2, "a second device"),
        (0x90, 1, "another sector size"),
        (0x94, 1, "another node size"),
        (0xb4, 0x01, "a free space tree that is not valid"),
        (0xbc, 0x73, "another default subvolume"),
        (0xbd, 0x07, "a UUID that was changed before"),
        (0xc4, 1, "another checksum"),
        (0xd3, 1, "a device of another size"),
    ];
    for (offset, value, reason) in changes {
        let mut bad = first.clone();
        assert_ne!(bad[SUPERBLOCK + offset], value, "{reason}");
        bad[SUPERBLOCK + offset] = value;
        assert!(Image::open(archive(&bad, &first)).is_err(), "{reason}");
    }
    // The filesystem ends somewhere in the last block, never before or after.
    let sized = |size: u64| {
        let mut block = first.clone();
        for at in [0x70, 0xd1] {
            block[SUPERBLOCK + at..SUPERBLOCK + at + 8].copy_from_slice(&size.to_le_bytes());
        }
        Image::open(archive(&block, &first)).is_ok()
    };
    let end = 2 * CHUNK as u64;
    assert!(sized(end) && sized(end - (1 << 20)) && sized(end - CHUNK as u64 + 4096));
    assert!(!sized(end - CHUNK as u64) && !sized(end + 4096) && !sized(0));
}

#[test]
fn damaged_or_short_blocks_fail_the_copy() {
    let first = first_block();
    let file = archive(&first, &first);
    let at = file.metadata().unwrap().len() - 1;
    let mut byte = [0];
    file.read_exact_at(&mut byte, at).unwrap();
    file.write_all_at(&[byte[0] ^ 1], at).unwrap();
    for file in [file, archive(&first, b"short")] {
        let image = Image::open(file).unwrap();
        assert!(image.restore(&scratch(), 2).is_err());
    }
}

#[test]
fn unsupported_zeroing_writes_zeroes_and_reports_real_errors() {
    let output = scratch();
    let mut existing = [123; 8192];
    output.write_all_at(&existing, 0).unwrap();
    let zeros = [0; 4096];
    write_block(&output, 4096, &zeros, || Err(Errno::NOTSUP)).unwrap();
    let error = write_block(&output, 0, &zeros, || Err(Errno::IO)).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(Errno::IO.raw_os_error()));
    output.read_exact_at(&mut existing, 0).unwrap();
    assert_eq!(existing[..4096], [123; 4096]);
    assert_eq!(existing[4096..], zeros);
    let mut nonzero = [0; 8192];
    nonzero[8191] = 1;
    write_block(&output, 0, &nonzero, || panic!("Unexpected zeroing")).unwrap();
    output.read_exact_at(&mut existing, 0).unwrap();
    assert_eq!(existing, nonzero);
}
