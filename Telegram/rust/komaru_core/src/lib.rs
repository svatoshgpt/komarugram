//! Native parts of KomaruGram, linked into the client as a static library.
//!
//! The C API lives in `ffi.rs` and is declared for C++ in
//! `include/komaru_core.h`.

mod color;
mod db;
mod filter;
mod ffi;
mod hw_decode;
mod log;
mod media_budget;
mod media_stats;
mod metadata;
mod packs;
mod rates;
mod sqlite;

pub use ffi::komaru_core_version as version;
