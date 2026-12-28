//! Data that `git` is given without a file on disk.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Write as _};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::process;

use rustix::fs::{MemfdFlags, memfd_create};

use super::commits::ObjectId;

const PACK_VERSION: u32 = 2;
const INDEX_MAGIC: &[u8] = b"\xfftOc";
const BLOB: u8 = 3;
/// The longest part that is stored without compression.
const MAX_STORED: usize = 0xffff;

/// A file that exists only while the server holds it open.
#[derive(Debug)]
pub(super) struct MemoryFile(File);

impl MemoryFile {
    pub fn new(content: &[u8]) -> io::Result<Self> {
        let mut file = File::from(memfd_create("repository-read", MemfdFlags::CLOEXEC)?);
        file.write_all(content)?;
        Ok(Self(file))
    }

    pub fn path(&self) -> PathBuf {
        path_of(&self.0)
    }
}

/// Where a program of the same user opens the very file that the server holds open, whatever has
/// taken its place in its directory.
pub(super) fn path_of(file: &File) -> PathBuf {
    PathBuf::from(format!("/proc/{}/fd/{}", process::id(), file.as_raw_fd()))
}

/// A pack of `git` with `contents`, and its index.
///
/// The checksums in it are zeros: `git` compares the one that both parts hold, and calculates it
/// only when it is told to verify a pack.
pub(super) fn pack(contents: &BTreeMap<ObjectId, Vec<u8>>) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let count = u32::try_from(contents.len()).map_err(io::Error::other)?;
    let mut ids = Vec::with_capacity(contents.len());
    let mut offsets = Vec::with_capacity(contents.len());
    let mut pack = Vec::new();
    pack.extend(b"PACK");
    pack.extend(PACK_VERSION.to_be_bytes());
    pack.extend(count.to_be_bytes());
    for (id, content) in contents {
        ids.push(id.to_bytes());
        offsets.push(u32::try_from(pack.len()).map_err(io::Error::other)?);
        add_blob(&mut pack, content);
    }
    let id_length = ids.first().map_or(0, Vec::len);
    let checksum = vec![0; id_length];
    pack.extend(&checksum);

    let mut index = INDEX_MAGIC.to_vec();
    index.extend(PACK_VERSION.to_be_bytes());
    for first in 0..=u8::MAX {
        let up_to = ids.partition_point(|id| id.first().is_some_and(|byte| *byte <= first));
        index.extend(
            u32::try_from(up_to)
                .map_err(io::Error::other)?
                .to_be_bytes(),
        );
    }
    index.extend(ids.iter().flatten());
    index.extend(ids.iter().flat_map(|_| [0; 4]));
    index.extend(offsets.iter().flat_map(|offset| offset.to_be_bytes()));
    index.extend(checksum.iter().chain(&checksum));
    Ok((pack, index))
}

/// Adds `content` as a zlib stream of stored blocks.
fn add_blob(pack: &mut Vec<u8>, content: &[u8]) {
    let mut left = content.len();
    let mut byte = BLOB << 4 | low_bits(left, 4);
    left >>= 4;
    while left > 0 {
        pack.push(byte | 0x80);
        byte = low_bits(left, 7);
        left >>= 7;
    }
    pack.push(byte);

    pack.extend([0x78, 0x01]);
    let mut rest = content;
    loop {
        let (part, later) = rest.split_at(rest.len().min(MAX_STORED));
        rest = later;
        pack.push(u8::from(rest.is_empty()));
        let length = u16::try_from(part.len()).unwrap_or(u16::MAX);
        pack.extend(length.to_le_bytes());
        pack.extend((!length).to_le_bytes());
        pack.extend(part);
        if rest.is_empty() {
            break;
        }
    }
    pack.extend(adler32(content).to_be_bytes());
}

fn low_bits(number: usize, bits: u32) -> u8 {
    u8::try_from(number & ((1 << bits) - 1)).unwrap_or(0)
}

fn adler32(content: &[u8]) -> u32 {
    const MODULUS: u32 = 65_521;
    /// How many bytes can be added before the sums have to be reduced.
    const MOST: usize = 5_552;
    let (mut low, mut high) = (1_u32, 0_u32);
    for part in content.chunks(MOST) {
        for byte in part {
            low += u32::from(*byte);
            high += low;
        }
        low %= MODULUS;
        high %= MODULUS;
    }
    high << 16 | low
}
