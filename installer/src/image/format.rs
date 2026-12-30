//! A standard concatenated Zstandard stream. Its first, skippable frame
//! contains an eight-byte version tag, then one little-endian u32 compressed
//! length per 2 MiB block. The index never defines output offsets.
pub const MAGIC: u32 = 0x184d_2a50;
pub const TAG: [u8; 8] = *b"A5OS-v1\0";
pub const CHUNK: usize = 2 << 20;
// The minimum 32 GiB disk must also fit GPT, an ESP and free space.
pub const MAX_CHUNKS: usize = (30_u64 << 30).div_euclid(CHUNK as u64) as usize;

/// Check the primary ext4 superblock before trusting a block count. The
/// builder uses a clean filesystem and 4 KiB blocks. A checksum seed lets
/// tune2fs assign each installation a fresh UUID without rewriting metadata.
pub fn check_ext4(first: &[u8], bytes: u64) -> anyhow::Result<()> {
    use anyhow::ensure;
    const CSUM_SEED: u32 = 0x2000;
    const RECOVER: u32 = 0x0004;
    let sb = &first[1024..2048];
    let word = |at| u32::from_le_bytes(sb[at..at + 4].try_into().unwrap());
    let blocks = u64::from(word(4)) | (u64::from(word(0x150)) << 32);
    let incompatible = word(0x60);
    ensure!(
        sb[0x38..0x3a] == 0xef53_u16.to_le_bytes()
            && sb[0x3a..0x3c] == 1_u16.to_le_bytes()
            && word(0x18) == 2
            && incompatible & (CSUM_SEED | RECOVER) == CSUM_SEED
            && blocks.checked_mul(4096) == Some(bytes),
        "Expected a clean ext4 image with 4 KiB blocks and metadata_csum_seed"
    );
    Ok(())
}
