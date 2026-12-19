//! INPUT:  Unity APK/XAPK archives, unpacked game dirs, and TOML/Lua plugins
//! OUTPUT:  Stage 1 library API for `rudroid-unity-tools`
//! POS:    root library exposing `apk`, `archive`, `metadata` and `plugin`
#![deny(unsafe_code)]

pub mod apk;
pub mod archive;
pub mod json;
pub mod metadata;
pub mod plugin;
pub mod sha256;
