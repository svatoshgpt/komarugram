//! Native parts of KomaruGram, linked into the client as a static library.
//!
//! The C API lives in `ffi.rs` and is declared for C++ in
//! `include/komaru_core.h`.

pub mod backup;
mod color;
mod config;
mod db;
mod dc;
mod feeds;
pub mod filter;
mod ffi;
mod handshake;
mod hw_decode;
mod json;
mod lists;
mod log;
mod media_budget;
mod media_stats;
mod metadata;
mod mtproto;
mod music;
mod packs;
mod permissions;
pub mod proxy;
mod rates;
pub use rates::completion_ex;
mod session;
mod sqlite;
mod tdf;
pub mod text;
mod tls;
mod translit;
mod websocket;
pub mod ws;

pub use ffi::komaru_core_version as version;
