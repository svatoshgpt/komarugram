# KomaruGram desktop in Rust

## Telegram on Windows x64

Extract both files from the Windows x64 GitHub Actions ZIP into an empty
folder. Keep `Updater.exe` next to `KomaruGram.exe` and launch `KomaruGram.exe`.
The GPUI client runs without Qt, Cargo or a setup script. It uses a separate
Telegram session. The included Windows updater can apply staged updates.
The Rust client does not yet download updates automatically.

One GitHub Actions run builds and tests the Rust core, command line tools
and client, builds the Windows updater and checks the final package.
The portable build embeds the project's Telegram application ID and hash
from GitHub Actions. They are recoverable from a distributed executable.
The client stores the bundled TDLib 1.8.71 runtime under
`%LOCALAPPDATA%\KomaruGram\Rust\tdlib-win-x64-1.8.71`. It checks each DLL
against the embedded copy and replaces missing or damaged files on startup.

## Local development

The default development build reads `TDESKTOP_API_ID` and `TDESKTOP_API_HASH`
at runtime. Obtain your own application settings at [my.telegram.org](https://my.telegram.org).
The preparation script checks the current environment and `out/CMakeCache.txt`
before prompting for missing values. Keep them out of source control.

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
