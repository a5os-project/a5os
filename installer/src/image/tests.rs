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
    let sb = &mut block[1024..];
    sb[4..8].copy_from_slice(&((2 * CHUNK / 4096) as u32).to_le_bytes());
    sb[0x18] = 2;
    sb[0x38..0x3c].copy_from_slice(&[0x53, 0xef, 1, 0]);
    sb[0x61] = 0x20;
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
    for offset in [4, 0x18, 0x38, 0x3a, 0x60, 0x61, 0x150] {
        let mut bad = first.clone();
        bad[1024 + offset] ^= 4;
        if offset == 0x61 {
            bad[1024 + offset] = 0;
        }
        assert!(Image::open(archive(&bad, &first)).is_err());
    }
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
