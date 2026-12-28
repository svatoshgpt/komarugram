pub mod archive;
pub mod badges;
#[cfg(windows)]
pub mod calculator;
pub mod capture;
#[cfg(all(windows, feature = "playback"))]
pub mod clipboard;
#[cfg(windows)]
mod http;
#[cfg(windows)]
pub mod mcp;
#[cfg(all(windows, feature = "playback"))]
pub mod playback;
#[cfg(windows)]
pub mod preferences;
pub mod telegram;
#[cfg(windows)]
pub mod update;
#[cfg(windows)]
pub mod voice;
