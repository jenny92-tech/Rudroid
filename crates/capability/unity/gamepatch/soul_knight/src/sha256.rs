//! INPUT:  bounded file byte streams
//! OUTPUT: SHA-256 identity delegated to `rudroid_common::sha256`
//! POS:    thin re-export keeping Soul Knight call sites free of duplicate hashing code

#![forbid(unsafe_code)]
pub use rudroid_common::sha256::*;

#[cfg(test)]
#[path = "../tests/unit/sha256.rs"]
mod tests;
