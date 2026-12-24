//! Reading the lossless wire format back, for tests of what a client is sent.

use super::format::{RGB8_CHUNKED_MAGIC, SA09_CHUNK_DESCRIPTOR_SIZE, SA09_HEADER_SIZE};

/// `(width, height, interleaved RGB8)` of an SA09 payload; panics on any other.
pub fn decode_sa09(payload: &[u8]) -> (u32, u32, Vec<u8>) {
    let word = |at: usize| u32::from_le_bytes(payload[at..at + 4].try_into().unwrap());
    assert_eq!(word(0), RGB8_CHUNKED_MAGIC, "not SA09");
    let (width, height, chunks) = (word(4), word(8), word(16) as usize);

    let mut rgb = Vec::new();
    let mut data = SA09_HEADER_SIZE + chunks * SA09_CHUNK_DESCRIPTOR_SIZE;
    for descriptor in (0..chunks).map(|i| SA09_HEADER_SIZE + i * SA09_CHUNK_DESCRIPTOR_SIZE) {
        let (compressed, size) = (word(descriptor) as usize, word(descriptor + 4) as usize);
        rgb.extend(lz4_flex::decompress(&payload[data..data + compressed], size).expect("a whole stripe"));
        data += compressed;
    }
    assert_eq!(data, payload.len(), "bytes after the last stripe");
    assert_eq!(rgb.len(), width as usize * height as usize * 3, "pixels missing");
    (width, height, rgb)
}
