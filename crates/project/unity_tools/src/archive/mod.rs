//! INPUT:  ZIP/APK/XAPK archives and raw DEFLATE byte streams
//! OUTPUT:  validated archive entries with streaming extraction and incremental CRC-32 verification
//! POS:    archive primitives shared by APK/XAPK handling and future Unity archive helpers
#![deny(unsafe_code)]

pub mod crc32;
#[allow(unsafe_code)]
pub mod deflate;
pub mod zip;
