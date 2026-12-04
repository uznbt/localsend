//! DVZip, the framing AirDrop's `/Upload` body uses.
//!
//! The body is a sequence of blocks. Each block starts with a big-endian
//! `u32`: the low 31 bits are the payload length and the top bit marks a
//! *stored* block. A stored block is raw bytes; otherwise the payload is a
//! zlib stream. Senders store a block when compression does not shrink it,
//! which is common for photos and video.
//!
//! Some third-party senders (OpenDrop) put a plain gzip stream in the body
//! instead. Apple's receiver accepts that, and so does this decoder.

use crate::airdrop::error::{AirdropError, Result};
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::io::{Read, Write};

/// The block size Apple's sender uses.
pub const BLOCK: usize = 64 * 1024;
const STORED: u32 = 0x8000_0000;
const MAX_BLOCK: u32 = 1024 * 1024;
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// Compresses `input` into a DVZip stream on `output`, returning the number of
/// raw bytes that were framed.
pub fn encode(input: &mut impl Read, output: &mut impl Write) -> Result<u64> {
    let mut raw = vec![0u8; BLOCK];
    let mut total = 0u64;
    loop {
        let mut filled = 0;
        while filled < raw.len() {
            match input.read(&mut raw[filled..])? {
                0 => break,
                read => filled += read,
            }
        }
        if filled == 0 {
            return Ok(total);
        }

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw[..filled])?;
        let compressed = encoder.finish()?;

        if compressed.len() < filled {
            output.write_all(&(compressed.len() as u32).to_be_bytes())?;
            output.write_all(&compressed)?;
        } else {
            output.write_all(&(STORED | filled as u32).to_be_bytes())?;
            output.write_all(&raw[..filled])?;
        }
        total += filled as u64;
    }
}

/// Decompresses a DVZip (or gzip) stream, writing at most `limit` bytes.
/// Returns the number of bytes written.
pub fn decode(input: &mut impl Read, output: &mut impl Write, limit: Option<u64>) -> Result<u64> {
    let mut magic = [0u8; 2];
    let read = read_up_to(input, &mut magic)?;
    let mut replay = std::io::Cursor::new(magic[..read].to_vec()).chain(input);
    if read == 2 && magic == GZIP_MAGIC {
        let mut decoder = GzDecoder::new(replay);
        return copy_limited(&mut decoder, output, limit);
    }

    let mut total = 0u64;
    let mut header = [0u8; 4];
    loop {
        let read = read_up_to(&mut replay, &mut header)?;
        if read == 0 {
            return Ok(total);
        }
        if read != 4 {
            return Err(AirdropError::Truncated {
                what: "dvzip block header",
                need: 4,
                have: read,
            });
        }
        let value = u32::from_be_bytes(header);
        let size = value & !STORED;
        if size > MAX_BLOCK {
            return Err(AirdropError::Malformed {
                what: "dvzip block",
                reason: "block is larger than the sender could have written",
            });
        }
        let mut payload = vec![0u8; size as usize];
        if read_up_to(&mut replay, &mut payload)? != payload.len() {
            return Err(AirdropError::Truncated {
                what: "dvzip block",
                need: payload.len(),
                have: 0,
            });
        }

        if value & STORED != 0 {
            check_limit(total, payload.len() as u64, limit)?;
            output.write_all(&payload)?;
            total += payload.len() as u64;
        } else {
            let mut decoder = ZlibDecoder::new(&payload[..]);
            total += copy_limited(&mut decoder, output, limit.map(|limit| limit - total))?;
        }
    }
}

/// Decompresses an in-memory body, for tests and small payloads.
pub fn decode_bytes(body: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    decode(&mut &body[..], &mut out, None)?;
    Ok(out)
}

fn copy_limited(
    reader: &mut impl Read,
    output: &mut impl Write,
    limit: Option<u64>,
) -> Result<u64> {
    let mut buffer = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(total);
        }
        check_limit(total, read as u64, limit)?;
        output.write_all(&buffer[..read])?;
        total += read as u64;
    }
}

fn check_limit(total: u64, additional: u64, limit: Option<u64>) -> Result<()> {
    if let Some(limit) = limit {
        if total + additional > limit {
            return Err(AirdropError::TooLarge {
                what: "dvzip body",
                limit,
            });
        }
    }
    Ok(())
}

fn read_up_to(reader: &mut impl Read, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match reader.read(&mut buffer[filled..])? {
            0 => break,
            read => filled += read,
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(len: usize, seed: u32) -> Vec<u8> {
        // Half compressible text, half pseudo-random bytes, so both the
        // compressed and the stored path are exercised.
        let mut state = seed;
        (0..len)
            .map(|index| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if index % 2 == 0 {
                    b'a' + (index % 26) as u8
                } else {
                    (state >> 24) as u8
                }
            })
            .collect()
    }

    #[test]
    fn round_trips_across_block_boundaries() {
        for len in [0, 1, 100, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 77] {
            let data = sample(len, len as u32);
            let mut framed = Vec::new();
            encode(&mut &data[..], &mut framed).unwrap();
            assert_eq!(decode_bytes(&framed).unwrap(), data, "length {len}");
        }
    }

    #[test]
    fn incompressible_blocks_are_stored() {
        let mut state = 7u32;
        let data: Vec<u8> = (0..BLOCK)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 16) as u8
            })
            .collect();
        let mut framed = Vec::new();
        encode(&mut &data[..], &mut framed).unwrap();
        let first = u32::from_be_bytes(framed[..4].try_into().unwrap());
        assert_ne!(first & STORED, 0, "random data should be stored");
        assert_eq!(decode_bytes(&framed).unwrap(), data);
    }

    #[test]
    fn gzip_bodies_are_accepted() {
        let data = sample(5000, 42);
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&data).unwrap();
        let body = encoder.finish().unwrap();
        assert_eq!(decode_bytes(&body).unwrap(), data);
    }

    #[test]
    fn a_truncated_block_is_an_error() {
        let data = sample(1000, 3);
        let mut framed = Vec::new();
        encode(&mut &data[..], &mut framed).unwrap();
        framed.truncate(framed.len() - 10);
        assert!(matches!(
            decode_bytes(&framed),
            Err(AirdropError::Truncated { .. })
        ));
    }

    #[test]
    fn the_limit_stops_decompression() {
        let data = vec![0u8; 4 * BLOCK];
        let mut framed = Vec::new();
        encode(&mut &data[..], &mut framed).unwrap();
        let mut out = Vec::new();
        assert!(matches!(
            decode(&mut &framed[..], &mut out, Some(1000)),
            Err(AirdropError::TooLarge { .. })
        ));
        assert!(out.len() <= 1000);
    }

    #[test]
    fn a_truncated_header_is_an_error() {
        assert!(matches!(
            decode_bytes(&[0x00, 0x00]),
            Err(AirdropError::Truncated { .. })
        ));
    }
}
