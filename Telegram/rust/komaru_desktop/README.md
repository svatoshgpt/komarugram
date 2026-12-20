# KomaruGram media diagnostics

Launch a build that contains the Rust media counters with `KOMARU_MEDIA_STATS`
set to a new CSV path. The app writes a sample every second. Start the GPUI
viewer with the same path while the capture runs or after it has ended.

```powershell
cargo run --manifest-path Telegram/rust/komaru_desktop/Cargo.toml -- C:/Temp/komaru-media.csv
```

Video decoders include the CPU and GPU paths used by the GIF panel and video
player. GPU frame counts cover decoded hardware frames still held by the client.
Fixed pool slots show the capacity reported by FFmpeg for the observed decoder
pools. Driver allocations and any other memory reported by Windows belong in
the system capture recorded alongside this CSV.
