# KomaruGram desktop in Rust

The GPUI client can browse a Telegram Desktop history export in JSON format.
Start the app and choose **Открыть экспорт**, or pass the export path directly.

```powershell
cargo run --locked --manifest-path Telegram/rust/komaru_desktop/Cargo.toml -- --export C:/Temp/result.json
```

The archive reader accepts a single conversation or a full export. It shows
message text, authors, dates and attachment types. The chat list and message
history render only the rows around the viewport.

## Media diagnostics

Launch a build that contains the Rust media counters with `KOMARU_MEDIA_STATS`
set to a new CSV path. The app writes a sample every second. Start the GPUI
viewer with the same path while the capture runs or after it has ended.

```powershell
cargo run --locked --manifest-path Telegram/rust/komaru_desktop/Cargo.toml -- --media-stats C:/Temp/komaru-media.csv
```

Video decoders include the CPU and GPU paths used by the GIF panel and video
player. GPU frame counts cover decoded hardware frames still held by the client.
Fixed pool slots show the capacity reported by FFmpeg for the observed decoder
pools. Driver allocations and any other memory reported by Windows belong in
the system capture recorded alongside this CSV.

## Tests

```powershell
cargo test --locked --no-default-features --lib --manifest-path Telegram/rust/komaru_desktop/Cargo.toml
```
