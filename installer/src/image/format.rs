//! A standard concatenated Zstandard stream. Its first, skippable frame
//! contains an eight-byte version tag, then one little-endian u32 compressed
//! length per 2 MiB block. The index never defines output offsets.
pub const MAGIC: u32 = 0x184d_2a50;
pub const TAG: [u8; 8] = *b"A5OS-v1\0";
pub const CHUNK: usize = 2 << 20;
// The minimum 32 GiB disk must also fit GPT, an ESP and free space.
pub const MAX_CHUNKS: usize = (30_u64 << 30).div_euclid(CHUNK as u64) as usize;

/// Btrfs keeps its first superblock here. The check needs this much data.
pub const SUPERBLOCK: usize = 64 << 10;
pub const CHECKED: usize = SUPERBLOCK + 4096;

/// Check the primary Btrfs superblock before trusting a size. The builder uses
/// a clean filesystem on one device, 4 KiB sectors and 16 KiB nodes. It ends in
/// the last block of the image, which the packer fills up with zeros. The exact
/// feature set matters. It leaves out a changed default subvolume, since the
/// system is always found by name, and an identity that was replaced before.
pub fn check_btrfs(first: &[u8], bytes: u64) -> anyhow::Result<()> {
    use anyhow::ensure;
    // Written completely. Any other flag marks a seed device, a metadata dump
    // or a change of UUID that did not finish.
    const WRITTEN: u64 = 1;
    // Mixed references, zstd, big nodes, extended references, skinny metadata
    // and no explicit holes.
    const INCOMPATIBLE: u64 = 0x1 | 0x10 | 0x20 | 0x40 | 0x100 | 0x200;
    // A valid free space tree and a block group tree, which mounts faster.
    const READ_ONLY: u64 = 0x1 | 0x2 | 0x8;
    let sb = &first[SUPERBLOCK..CHECKED];
    let word = |at: usize| u32::from_le_bytes(sb[at..at + 4].try_into().unwrap());
    let long = |at: usize| u64::from_le_bytes(sb[at..at + 8].try_into().unwrap());
    let (start, flags, log) = (long(0x30), long(0x38), long(0x60));
    let (total, devices, device) = (long(0x70), long(0x88), long(0xd1));
    let (compatible, incompatible) = (long(0xb4), long(0xbc));
    let checksum = u16::from_le_bytes(sb[0xc4..0xc6].try_into()?);
    ensure!(
        sb[0x40..0x48] == *b"_BHRfS_M"
            && start == SUPERBLOCK as u64
            && flags == WRITTEN
            && log == 0
            && devices == 1
            && (word(0x90), word(0x94), checksum) == (4096, 16384, 0)
            && (compatible, incompatible) == (READ_ONLY, INCOMPATIBLE)
            && device == total
            && bytes
                .checked_sub(total)
                .is_some_and(|rest| rest < CHUNK as u64),
        "Expected a clean Btrfs image on one device with the features of the A5OS desktop"
    );
    Ok(())
}
