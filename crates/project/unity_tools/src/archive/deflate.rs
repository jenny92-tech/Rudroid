//! INPUT:  a `Read` stream of raw DEFLATE bytes from a ZIP member and a strict output byte ceiling
//! OUTPUT:  decompressed bytes streamed into a `Write` sink with fixed 128 KiB peak buffer memory
//! POS:    sole unsafe FFI boundary in `unity_tools`, wrapping system `libz` (`inflateInit2_(-15)`)
#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
use std::io::{Read, Write};

pub const STREAM_CHUNK_BYTES: usize = 64 * 1024;

const Z_OK: c_int = 0;
const Z_STREAM_END: c_int = 1;
const Z_BUF_ERROR: c_int = -5;
const Z_NO_FLUSH: c_int = 0;
const ZLIB_VERSION: &[u8] = b"1.2.11\0";

#[repr(C)]
struct ZStream {
    next_in: *const u8,
    avail_in: c_uint,
    total_in: c_ulong,
    next_out: *mut u8,
    avail_out: c_uint,
    total_out: c_ulong,
    msg: *const c_char,
    state: *mut c_void,
    zalloc: *mut c_void,
    zfree: *mut c_void,
    opaque: *mut c_void,
    data_type: c_int,
    adler: c_ulong,
    reserved: c_ulong,
}

#[link(name = "z")]
extern "C" {
    fn inflateInit2_(
        strm: *mut ZStream,
        window_bits: c_int,
        version: *const c_char,
        stream_size: c_int,
    ) -> c_int;
    fn inflate(strm: *mut ZStream, flush: c_int) -> c_int;
    fn inflateEnd(strm: *mut ZStream) -> c_int;
}

struct InflateGuard {
    strm: ZStream,
    initialized: bool,
}

impl Drop for InflateGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: `self.strm` was initialized in-place by `inflateInit2_` and is ended once.
            unsafe {
                let _ = inflateEnd(&mut self.strm);
            }
        }
    }
}

/// Stream-inflate a raw DEFLATE payload (windowBits = -15) from `reader` into `sink`.
/// Uses fixed 64 KiB input and 64 KiB output buffers (O(1) peak memory for any member size).
pub fn inflate_raw_stream<R: Read, W: Write>(
    reader: &mut R,
    max_out_bytes: u64,
    sink: &mut W,
) -> Result<u64, String> {
    let mut guard = InflateGuard {
        strm: ZStream {
            next_in: std::ptr::null(),
            avail_in: 0,
            total_in: 0,
            next_out: std::ptr::null_mut(),
            avail_out: 0,
            total_out: 0,
            msg: std::ptr::null(),
            state: std::ptr::null_mut(),
            zalloc: std::ptr::null_mut(),
            zfree: std::ptr::null_mut(),
            opaque: std::ptr::null_mut(),
            data_type: 0,
            adler: 0,
            reserved: 0,
        },
        initialized: false,
    };
    // SAFETY: `guard.strm` is zero-initialized in place and matches C `z_stream` ABI;
    // `guard` stays pinned on the stack for the duration of this function and calls `inflateEnd` in Drop.
    let init_rc = unsafe {
        inflateInit2_(
            &mut guard.strm,
            -15,
            ZLIB_VERSION.as_ptr().cast::<c_char>(),
            std::mem::size_of::<ZStream>() as c_int,
        )
    };
    if init_rc != Z_OK {
        return Err(format!("zlib inflateInit2 failed ({init_rc})"));
    }
    guard.initialized = true;

    let mut in_buf = vec![0u8; STREAM_CHUNK_BYTES];
    let mut out_buf = vec![0u8; STREAM_CHUNK_BYTES];
    let mut eof = false;
    let mut written = 0u64;

    loop {
        if guard.strm.avail_in == 0 && !eof {
            let n = loop {
                match reader.read(&mut in_buf) {
                    Ok(n) => break n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(format!("read compressed stream failed: {e}")),
                }
            };
            if n == 0 {
                eof = true;
                guard.strm.next_in = std::ptr::null();
                guard.strm.avail_in = 0;
            } else {
                guard.strm.next_in = in_buf.as_ptr();
                guard.strm.avail_in = n as c_uint;
            }
        }

        guard.strm.next_out = out_buf.as_mut_ptr();
        guard.strm.avail_out = out_buf.len() as c_uint;

        // SAFETY: `in_buf` and `out_buf` remain live and unmoved across the synchronous `inflate` call.
        let rc = unsafe { inflate(&mut guard.strm, Z_NO_FLUSH) };
        let produced = out_buf.len() - (guard.strm.avail_out as usize);
        if produced > 0 {
            written = written
                .checked_add(produced as u64)
                .ok_or("decompressed size overflow")?;
            if written > max_out_bytes {
                return Err(format!(
                    "decompressed member exceeded max limit ({max_out_bytes} bytes)"
                ));
            }
            sink.write_all(&out_buf[..produced])
                .map_err(|e| format!("write failed during inflate: {e}"))?;
        }

        match rc {
            Z_STREAM_END => return Ok(written),
            Z_OK => {
                if produced == 0 && guard.strm.avail_in == 0 && eof {
                    return Err("truncated DEFLATE stream".to_owned());
                }
            }
            Z_BUF_ERROR => {
                if produced == 0 && guard.strm.avail_in == 0 && eof {
                    return Err("truncated DEFLATE stream".to_owned());
                }
                if produced == 0 && guard.strm.avail_in > 0 {
                    return Err("zlib inflate stalled (Z_BUF_ERROR)".to_owned());
                }
            }
            err => return Err(format!("zlib inflate error ({err})")),
        }
    }
}
