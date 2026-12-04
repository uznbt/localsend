//! SVR4 "newc" CPIO archives, the container AirDrop puts inside DVZip.
//!
//! Every `/Upload` body is a DVZip stream that wraps one CPIO archive holding
//! all the files of the transfer. Apple writes the portable `newc` variant
//! (`070701`), which stores metadata as ASCII hex so it survives any host, and
//! names the entries `./<file>`. The reader here only accepts `newc`; the
//! older `odc` and binary variants are not produced by any AirDrop sender.

use crate::airdrop::error::{AirdropError, Result};
use std::io::{Read, Write};

/// The `newc` magic, followed by thirteen 8-digit hex fields.
const MAGIC: &[u8; 6] = b"070701";
const HEADER_LEN: usize = 110;
const TRAILER: &str = "TRAILER!!!";
const ALIGN: usize = 4;
const ARCHIVE_ALIGN: usize = 512;
/// The largest name any sender can reasonably write. Longer names are either
/// corrupt or an attempt to exhaust memory.
const MAX_NAME_LEN: usize = 4096;

const S_IFMT: u32 = 0o170000;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;

/// Metadata of one archive member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub mode: u32,
    pub size: u64,
    pub mtime: u32,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.mode & S_IFMT == S_IFDIR
    }

    pub fn is_file(&self) -> bool {
        self.mode & S_IFMT == S_IFREG
    }
}

/// Writes a `newc` archive to a stream.
pub struct Writer<W: Write> {
    inner: W,
    ino: u32,
    mtime: u32,
    written: u64,
}

impl<W: Write> Writer<W> {
    pub fn new(inner: W) -> Self {
        let mtime = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as u32)
            .unwrap_or(0);
        Self {
            inner,
            ino: 1,
            mtime,
            written: 0,
        }
    }

    /// Adds a directory. The name should already be in the sender's `./name`
    /// form.
    pub fn write_dir(&mut self, name: &str) -> Result<()> {
        self.write_header(name, S_IFDIR | 0o755, 0)?;
        Ok(())
    }

    /// Adds a regular file of `size` bytes read from `data`.
    pub fn write_file(&mut self, name: &str, size: u64, data: &mut impl Read) -> Result<()> {
        self.write_header(name, S_IFREG | 0o644, size)?;
        let copied = std::io::copy(&mut data.take(size), &mut self.inner)?;
        if copied != size {
            return Err(AirdropError::Malformed {
                what: "cpio entry",
                reason: "file data ended before the announced size",
            });
        }
        self.written += size;
        self.pad(size as usize)
    }

    /// Adds a regular file held in memory.
    pub fn write_file_bytes(&mut self, name: &str, data: &[u8]) -> Result<()> {
        self.write_file(name, data.len() as u64, &mut &data[..])
    }

    /// Writes the trailer and pads the archive to a multiple of 512 bytes,
    /// then returns the wrapped stream.
    pub fn finish(mut self) -> Result<W> {
        self.write_header(TRAILER, 0, 0)?;
        let padding = (ARCHIVE_ALIGN - (self.written as usize % ARCHIVE_ALIGN)) % ARCHIVE_ALIGN;
        self.write_zeros(padding)?;
        Ok(self.inner)
    }

    fn write_header(&mut self, name: &str, mode: u32, size: u64) -> Result<()> {
        if name.is_empty() || name.contains('\0') {
            return Err(AirdropError::Malformed {
                what: "cpio entry",
                reason: "empty or NUL-containing name",
            });
        }
        let name = name.as_bytes();
        let namesize = name.len() + 1;
        let fields = [
            self.ino,
            mode,
            0,
            0,
            1,
            self.mtime,
            size as u32,
            0,
            0,
            0,
            0,
            namesize as u32,
            0,
        ];

        let mut header = [0u8; HEADER_LEN];
        header[..MAGIC.len()].copy_from_slice(MAGIC);
        for (index, field) in fields.iter().enumerate() {
            let offset = MAGIC.len() + index * 8;
            header[offset..offset + 8].copy_from_slice(format!("{field:08x}").as_bytes());
        }

        self.inner.write_all(&header)?;
        self.inner.write_all(name)?;
        self.inner.write_all(&[0])?;
        self.written += (HEADER_LEN + namesize) as u64;
        self.pad(HEADER_LEN + namesize)?;
        self.ino = self.ino.wrapping_add(1);
        Ok(())
    }

    fn pad(&mut self, len: usize) -> Result<()> {
        let padding = (ALIGN - (len % ALIGN)) % ALIGN;
        self.write_zeros(padding)
    }

    fn write_zeros(&mut self, count: usize) -> Result<()> {
        if count == 0 {
            return Ok(());
        }
        const ZEROS: [u8; 16] = [0; 16];
        let mut left = count;
        while left > 0 {
            let chunk = left.min(ZEROS.len());
            self.inner.write_all(&ZEROS[..chunk])?;
            left -= chunk;
        }
        self.written += count as u64;
        Ok(())
    }
}

/// Reads a `newc` archive from a stream.
pub struct Reader<R: Read> {
    inner: R,
    data_left: u64,
    finished: bool,
}

impl<R: Read> Reader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            data_left: 0,
            finished: false,
        }
    }

    /// Reads the next member. `None` means the trailer was reached. The
    /// previous member's data must have been consumed with [`Self::copy_data`]
    /// (or [`Self::skip_data`]) before calling this.
    pub fn next_entry(&mut self) -> Result<Option<Entry>> {
        if self.finished {
            return Ok(None);
        }
        self.skip_data()?;

        let mut header = [0u8; HEADER_LEN];
        match self.inner.read_exact(&mut header) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(AirdropError::Truncated {
                    what: "cpio header",
                    need: HEADER_LEN,
                    have: 0,
                })
            }
            Err(error) => return Err(error.into()),
        }
        if &header[..MAGIC.len()] != MAGIC {
            return Err(AirdropError::Unsupported {
                what: "cpio format",
                value: String::from_utf8_lossy(&header[..MAGIC.len()]).into_owned(),
            });
        }

        let mode = parse_field(&header, 1)?;
        let mtime = parse_field(&header, 5)?;
        let size = parse_field(&header, 6)? as u64;
        let namesize = parse_field(&header, 11)? as usize;
        if namesize == 0 || namesize > MAX_NAME_LEN {
            return Err(AirdropError::Malformed {
                what: "cpio header",
                reason: "name length out of range",
            });
        }

        let mut name = vec![0u8; namesize];
        self.inner.read_exact(&mut name)?;
        if name.pop() != Some(0) {
            return Err(AirdropError::Malformed {
                what: "cpio name",
                reason: "name is not NUL-terminated",
            });
        }
        let name = String::from_utf8(name).map_err(|_| AirdropError::Malformed {
            what: "cpio name",
            reason: "name is not UTF-8",
        })?;
        self.skip_padding(HEADER_LEN + namesize)?;

        if name == TRAILER {
            self.finished = true;
            self.skip_data()?;
            return Ok(None);
        }
        if !is_relative(&name) {
            return Err(AirdropError::Malformed {
                what: "cpio name",
                reason: "name is absolute or escapes the archive",
            });
        }

        self.data_left = size;
        Ok(Some(Entry {
            name,
            mode,
            size,
            mtime,
        }))
    }

    /// Copies the current member's data to `out`, exactly `entry.size` bytes,
    /// and consumes its padding.
    pub fn copy_data(&mut self, entry: &Entry, out: &mut impl Write) -> Result<()> {
        let copied = std::io::copy(&mut (&mut self.inner).take(self.data_left), out)?;
        if copied != entry.size {
            return Err(AirdropError::Truncated {
                what: "cpio data",
                need: entry.size as usize,
                have: copied as usize,
            });
        }
        self.data_left = 0;
        self.skip_padding(entry.size as usize)
    }

    /// Discards the current member's data.
    pub fn skip_data(&mut self) -> Result<()> {
        if self.data_left > 0 {
            let skipped = std::io::copy(
                &mut (&mut self.inner).take(self.data_left),
                &mut std::io::sink(),
            )?;
            if skipped != self.data_left {
                return Err(AirdropError::Truncated {
                    what: "cpio data",
                    need: self.data_left as usize,
                    have: skipped as usize,
                });
            }
            let size = self.data_left;
            self.data_left = 0;
            self.skip_padding(size as usize)?;
        }
        Ok(())
    }

    fn skip_padding(&mut self, len: usize) -> Result<()> {
        let padding = (ALIGN - (len % ALIGN)) % ALIGN;
        if padding > 0 {
            let mut buffer = [0u8; ALIGN];
            self.inner.read_exact(&mut buffer[..padding])?;
        }
        Ok(())
    }
}

fn parse_field(header: &[u8; HEADER_LEN], index: usize) -> Result<u32> {
    let offset = MAGIC.len() + index * 8;
    let text =
        std::str::from_utf8(&header[offset..offset + 8]).map_err(|_| AirdropError::Malformed {
            what: "cpio header",
            reason: "field is not ASCII",
        })?;
    u32::from_str_radix(text, 16).map_err(|_| AirdropError::Malformed {
        what: "cpio header",
        reason: "field is not hexadecimal",
    })
}

fn is_relative(name: &str) -> bool {
    !name.starts_with('/') && !name.split('/').any(|part| part == "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(archive: &[u8]) -> Vec<(Entry, Vec<u8>)> {
        let mut reader = Reader::new(archive);
        let mut entries = Vec::new();
        while let Some(entry) = reader.next_entry().unwrap() {
            let mut data = Vec::new();
            reader.copy_data(&entry, &mut data).unwrap();
            entries.push((entry, data));
        }
        entries
    }

    #[test]
    fn round_trips_files_and_directories() {
        let mut writer = Writer::new(Vec::new());
        writer.write_dir("./folder").unwrap();
        writer.write_file_bytes("./folder/a.txt", b"hello").unwrap();
        writer
            .write_file_bytes("./folder/b.bin", &[0xAA; 5000])
            .unwrap();
        writer.write_file_bytes("./empty", b"").unwrap();
        let archive = writer.finish().unwrap();

        assert_eq!(archive.len() % ARCHIVE_ALIGN, 0);
        let entries = read_all(&archive);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].0.name, "./folder");
        assert!(entries[0].0.is_dir());
        assert_eq!(entries[1].0.name, "./folder/a.txt");
        assert_eq!(entries[1].1, b"hello");
        assert_eq!(entries[2].1, vec![0xAA; 5000]);
        assert_eq!(entries[3].1, b"");
    }

    #[test]
    fn every_alignment_round_trips() {
        for size in 0..9 {
            let mut writer = Writer::new(Vec::new());
            writer.write_file_bytes("./x", &vec![7u8; size]).unwrap();
            writer.write_file_bytes("./y", b"tail").unwrap();
            let archive = writer.finish().unwrap();
            let entries = read_all(&archive);
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].1.len(), size);
            assert_eq!(entries[1].1, b"tail");
        }
    }

    #[test]
    fn a_missing_trailer_is_an_error() {
        let mut writer = Writer::new(Vec::new());
        writer.write_file_bytes("./x", b"data").unwrap();
        let mut archive = writer.finish().unwrap();
        // Keep the first entry but cut the trailer in half.
        archive.truncate(HEADER_LEN + 4 + 2 + 4 + 10);
        let mut reader = Reader::new(&archive[..]);
        assert!(reader.next_entry().unwrap().is_some());
        assert!(matches!(
            reader.next_entry(),
            Err(AirdropError::Truncated { .. })
        ));
    }

    #[test]
    fn absolute_and_parent_names_are_rejected() {
        for name in ["/etc/passwd", "../escape", "./a/../../b"] {
            let mut writer = Writer::new(Vec::new());
            writer.write_file_bytes(name, b"x").unwrap();
            let archive = writer.finish().unwrap();
            let mut reader = Reader::new(&archive[..]);
            assert!(
                matches!(reader.next_entry(), Err(AirdropError::Malformed { .. })),
                "{name} was accepted"
            );
        }
    }

    #[test]
    fn a_short_file_is_an_error() {
        let mut writer = Writer::new(Vec::new());
        writer.write_file_bytes("./x", b"data").unwrap();
        let archive = writer.finish().unwrap();
        // Point the size field at more data than the archive holds.
        let mut broken = archive.clone();
        broken[6 + 6 * 8..6 + 7 * 8].copy_from_slice(b"000000ff");
        broken.truncate(HEADER_LEN + 4 + 2 + 4);
        let mut reader = Reader::new(&broken[..]);
        let entry = reader.next_entry().unwrap().unwrap();
        assert!(matches!(
            reader.copy_data(&entry, &mut std::io::sink()),
            Err(AirdropError::Truncated { .. })
        ));
    }

    #[test]
    fn skipping_data_keeps_the_reader_in_sync() {
        let mut writer = Writer::new(Vec::new());
        writer.write_file_bytes("./skip", &[1; 33]).unwrap();
        writer.write_file_bytes("./keep", b"kept").unwrap();
        let archive = writer.finish().unwrap();

        let mut reader = Reader::new(&archive[..]);
        let first = reader.next_entry().unwrap().unwrap();
        assert_eq!(first.name, "./skip");
        reader.skip_data().unwrap();
        let second = reader.next_entry().unwrap().unwrap();
        let mut data = Vec::new();
        reader.copy_data(&second, &mut data).unwrap();
        assert_eq!(data, b"kept");
    }
}
