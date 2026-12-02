//! INPUT:  Linux procfs key/value records (kernel kB means KiB).
//! OUTPUT:  Optional unsigned counters and an independent file-read result.
//! POS:    Linux measurement shared by Unity pressure and NX allocation guards.
#![cfg_attr(not(test), no_std)]

use core::ffi::CStr;
#[cfg(target_os = "linux")]
use core::ffi::{c_char, c_int, c_void};

/// The policy for absent counters belongs to the caller.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct MemInfo {
    pub total: Option<u64>,
    pub available: Option<u64>,
    pub free: Option<u64>,
    pub swap_total: Option<u64>,
    pub swap_free: Option<u64>,
}

fn record(line: &[u8]) -> Option<(&[u8], u64)> {
    let mut words = line
        .split(|b| b.is_ascii_whitespace())
        .filter(|w| !w.is_empty());
    let key = words.next()?;
    let digits = words.next()?;
    if words.next()? != b"kB" || words.next().is_some() {
        return None;
    }
    let mut value = 0u64;
    for &digit in digits {
        if !digit.is_ascii_digit() {
            return None;
        }
        value = value
            .checked_mul(10)?
            .checked_add(u64::from(digit - b'0'))?;
    }
    Some((key, value))
}

pub fn kib_field(text: &str, wanted: &str) -> Option<u64> {
    text.as_bytes()
        .split(|&b| b == b'\n')
        .filter_map(record)
        .find(|(key, _)| *key == wanted.as_bytes())
        .map(|(_, value)| value)
}

impl MemInfo {
    pub fn parse(text: &[u8]) -> Self {
        let mut info = Self::default();
        for line in text.split(|&b| b == b'\n') {
            info.insert(line);
        }
        info
    }

    fn insert(&mut self, line: &[u8]) {
        let Some((key, value)) = record(line) else {
            return;
        };
        let slot = match key {
            b"MemAvailable:" => &mut self.available,
            b"MemFree:" => &mut self.free,
            b"MemTotal:" => &mut self.total,
            b"SwapTotal:" => &mut self.swap_total,
            b"SwapFree:" => &mut self.swap_free,
            _ => return,
        };
        slot.get_or_insert(value);
    }

    pub fn read() -> Result<Self, ReadError> {
        Self::read_from(c"/proc/meminfo")
    }

    pub fn read_from(path: &CStr) -> Result<Self, ReadError> {
        Self::read_until(path, Some(16384), |_| false)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn read_until(
        _: &CStr,
        _: Option<usize>,
        _: impl Fn(&Self) -> bool,
    ) -> Result<Self, ReadError> {
        Err(ReadError::Unsupported)
    }

    #[cfg(target_os = "linux")]
    pub fn read_until(
        path: &CStr,
        limit: Option<usize>,
        done: impl Fn(&Self) -> bool,
    ) -> Result<Self, ReadError> {
        let mut info = Self::default();
        let mut count = 0usize;
        let mut continuation = false;
        let mut buf = [0 as c_char; 256];
        // SAFETY: paths are NUL terminated. We own and close the stream.
        // A successful fgets terminates within buf and returns its start.
        // errno is thread local and captured before any further libc call.
        unsafe {
            let stream = fopen(path.as_ptr(), c"re".as_ptr());
            if stream.is_null() {
                return Err(ReadError::Io(*__errno_location()));
            }
            let result = loop {
                if fgets(buf.as_mut_ptr(), buf.len() as c_int, stream).is_null() {
                    break if ferror(stream) != 0 {
                        Err(ReadError::Io(*__errno_location()))
                    } else {
                        Ok(info)
                    };
                }
                let line = CStr::from_ptr(buf.as_ptr()).to_bytes();
                count = count.saturating_add(line.len());
                if limit.is_some_and(|max| count >= max) {
                    break Err(ReadError::TooLarge);
                }
                let partial = line.len() == buf.len() - 1 && !line.ends_with(b"\n");
                if !partial && !continuation {
                    info.insert(line);
                    if done(&info) {
                        break Ok(info);
                    }
                }
                continuation = partial;
            };
            fclose(stream);
            result
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReadError {
    Io(i32),
    TooLarge,
    #[cfg(not(target_os = "linux"))]
    Unsupported,
}

// Linux/glibc, shared by the two ARM64 Linux entry points.
#[cfg(target_os = "linux")]
extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fgets(buf: *mut c_char, size: c_int, stream: *mut c_void) -> *mut c_char;
    fn ferror(stream: *mut c_void) -> c_int;
    fn fclose(stream: *mut c_void) -> c_int;
    fn __errno_location() -> *mut c_int;
}
