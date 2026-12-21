//! INPUT:  byte slices streamed during ZIP extraction or integrity checks
//! OUTPUT:  IEEE 802.3 CRC-32 checksums with O(1) memory overhead
//! POS:    incremental CRC-32 verifier ensuring corrupted ZIP/APK entries never succeed silently
#![forbid(unsafe_code)]

use std::io::{self, Write};

const fn build_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

const CRC32_TABLE: [u32; 256] = build_table();

#[derive(Debug, Clone)]
pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    pub fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        let mut c = self.state;
        for &b in bytes {
            let idx = ((c ^ u32::from(b)) & 0xFF) as usize;
            c = (c >> 8) ^ CRC32_TABLE[idx];
        }
        self.state = c;
    }

    pub fn finish(&self) -> u32 {
        !self.state
    }
}

pub fn crc32_bytes(bytes: &[u8]) -> u32 {
    let mut h = Crc32::new();
    h.update(bytes);
    h.finish()
}

/// Streaming writer that computes CRC-32 incrementally while enforcing a hard byte ceiling.
pub struct Crc32Writer<'a, W: Write> {
    inner: &'a mut W,
    crc: Crc32,
    written: u64,
    max_bytes: u64,
}

impl<'a, W: Write> Crc32Writer<'a, W> {
    pub fn new(inner: &'a mut W, max_bytes: u64) -> Self {
        Self {
            inner,
            crc: Crc32::new(),
            written: 0,
            max_bytes,
        }
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    pub fn finish_crc32(&self) -> u32 {
        self.crc.finish()
    }
}

impl<W: Write> Write for Crc32Writer<'_, W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let next = self
            .written
            .checked_add(buf.len() as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "byte count overflow"))?;
        if next > self.max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("output exceeded max limit ({} bytes)", self.max_bytes),
            ));
        }
        let n = self.inner.write(buf)?;
        self.crc.update(&buf[..n]);
        self.written += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
