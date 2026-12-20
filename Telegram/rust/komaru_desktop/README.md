# KomaruGram desktop in Rust

## Telegram on Windows x64

The standalone GPUI client uses the TDLib JSON interface. It runs without
Qt and keeps its own Telegram session. Use an application ID and hash from
[my.telegram.org](https://my.telegram.org) in the current PowerShell session.
The client reads `TDESKTOP_API_ID` and `TDESKTOP_API_HASH` at runtime.
The preparation script uses the current environment first and then checks
`out/CMakeCache.txt`. Pass `-CMakeCache` to select another local cache.
With `-PromptApi` it asks for missing settings locally and masks the hash.
The values last for this shell session. Keep them out of source control.

For the Windows x64 GitHub Actions package, extract the entire ZIP and run
`Start-KomaruGram.ps1` in PowerShell. It verifies the bundled DLLs and prompts
for missing application credentials locally. The package contains no API
credentials or user sessions. If both variables are already set, launch
`KomaruGram.exe` directly. The packaged client does not require Cargo or Qt.

From the repository root with a Rust toolchain installed, run the following
commands in the same PowerShell window.

```powershell
.\Telegram\rust\komaru_desktop\prepare-tdlib.ps1 -PromptApi
cargo run --locked --manifest-path Telegram/rust/komaru_desktop/Cargo.toml -- --live
```

The script verifies the local DLLs and downloads the pinned
[tdlib.native.win-x64 package](https://www.nuget.org/packages/tdlib.native.win-x64/1.8.71)
only if needed. It checks the archive and each DLL against SHA-256 hashes and
sets `KOMARU_TDJSON` for this shell. To use your own TDLib, set that variable
to the absolute path of a trusted `tdjson.dll`, or place it and its dependencies
next to the executable. The client loads native code from that location.

Sign in by phone or scan the QR code in Telegram under **Settings → Devices**.
Enter verification codes and the cloud password only in the app. A normal
window close keeps the session. **Выйти → Завершить сеанс** logs out this
client. Restart to sign in again.

TDLib stores its profile in `%LOCALAPPDATA%\KomaruGram\Rust\tdlib`.
Windows DPAPI protects the database key for the current Windows user. Keep
`key.dpapi` with the profile. Downloaded files are separate from the encrypted
database. The application leaves Telegram Desktop's `tdata` alone.

The main list, archive, chat search and message history use TDLib updates.
Use **Показать раньше**, **Позже** and **К новым** to navigate history. The
Rust view keeps up to 1000 rows of the selected chat. TDLib manages its own
cache. Press Enter to search or send a text message. Local drafts survive
chat switches until the window closes. Attachments are shown as labels and
captions. Secret chats, registration, calls and media playback are unavailable.

## Offline history

Pass `--export` to choose a JSON history file, or supply its path directly.
This mode does not start TDLib.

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

On Windows, run the following after preparing TDLib to include the native
test. It creates a temporary profile on the test data center, waits for the
phone number prompt, closes TDLib and removes the temporary profile. It does
not sign in or send messages.

```powershell
cargo test --locked --no-default-features --lib --manifest-path Telegram/rust/komaru_desktop/Cargo.toml -- --include-ignored
```
