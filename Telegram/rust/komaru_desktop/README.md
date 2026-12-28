# KomaruGram desktop in Rust

## Telegram on Windows x64

Extract both files from the Windows x64 GitHub Actions ZIP into an empty
folder. Keep `Updater.exe` next to `KomaruGram.exe` and launch `KomaruGram.exe`.
The GPUI client runs without Qt, Cargo or a setup script. It uses a separate
Telegram session. Keep the installation folder writable for portable updates.

One GitHub Actions run builds and tests the Rust core, command line tools
and client, builds the Windows updater and checks the final package.
The portable build embeds the project's Telegram application ID and hash
from GitHub Actions. They are recoverable from a distributed executable.
The client stores the bundled TDLib 1.8.71 runtime under
`%LOCALAPPDATA%\KomaruGram\Rust\tdlib-win-x64-1.8.71`. It checks each DLL
against the embedded copy and replaces missing or damaged files on startup.

The installation ZIP still contains only the two executables.

## Portable updates on Windows x64

Update checks are off by default. A participating build needs the compile-time
settings `KOMARU_RUST_UPDATE_CHANNEL=rust-windows-x64`, a positive
`KOMARU_RUST_BUILD_ID` and `KOMARU_RUST_UPDATE_PUBLIC_KEY`. The public key
is Base64 of the DER PKCS#1 RSA public key returned by
`[Convert]::ToBase64String($signingKey.ExportRSAPublicKey())`. The Windows
workflow reads the channel and public key from repository variables and uses
the GitHub run ID for the build. It has read-only repository permissions.
Keep the private signing key offline. Key rotation requires a client update
signed with the previous key.

The live client checks the public `svatoshgpt/komarugram` prerelease tagged
`rust-windows-x64` after 15 seconds and then hourly. It retries failures after
15 minutes. The newest pair above the installed ID must have a matching detached
signature. For example, `KomaruGram-123.exe` and `Updater-123.exe` require
`KomaruGram-123.sig`. Before downloading the executables the client checks
the signature over the repository, Windows channel, build ID, names, sizes
and SHA-256 digests using the embedded public key. An absent or invalid
signature blocks installation. The UI shows progress for each download
and indicates when the package is being checked.

The client rechecks the two cached downloads under
`%LOCALAPPDATA%\KomaruGram\Rust\updates` against the release metadata. The
new Updater applies the package in a temporary directory. The client checks
the window, TDLib with a temporary profile and the embedded build ID before
offering a restart. Choosing restart replaces both executables and keeps one
backup under `.komaru-rust-previous`. If the new process fails to confirm its
window within 60 seconds, the previous pair is restored and relaunched.
This does not roll back Telegram account data or recover from power loss
during replacement.

To prepare the two versioned files locally, use a trusted, extracted Actions
package built with the channel enabled. Pass its original run ID and a new
destination directory. To sign locally in PowerShell 7, pass an RSA object
with a 2048 to 8192 bit private key and the same public key as the client.
The commands below write files locally. The signature is a release asset
and stays outside the two-file installation ZIP.

```powershell
./Telegram/rust/komaru_desktop/updater/prepare-update.ps1 -Package $package -BuildId $runId -Destination $destination
./Telegram/rust/komaru_desktop/updater/sign-update.ps1 -Directory $destination -BuildId $runId -SigningKey $signingKey -PublicKey $publicKey
```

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

If Telegram is blocked, click the shield on the sign-in screen or open
**Settings → Proxy**. Paste a `t.me/proxy` or `tg://proxy` link, an MTProto
address as `server:port:secret`, or a `socks5://` or `http://` address.
A bare `server:port` is treated as SOCKS5. TDLib stores the list per profile.

Sign in by phone or scan the QR code in Telegram under **Settings → Devices**.
Enter verification codes and the cloud password only in the app. A normal
window close keeps the session. **Выйти → Завершить сеанс** logs out this
client. Restart to sign in again.

TDLib stores the primary profile in `%LOCALAPPDATA%\KomaruGram\Rust\tdlib`.
The menu and sign-in screen can switch to a second account in the sibling
`tdlib-2` directory. Switching restarts the app with a different database,
file cache and key. Only one account is active at a time. Interface settings
are shared. Finish calls and let drafts sync before switching.
Windows DPAPI protects the database key for the current Windows user. Keep
`key.dpapi` with the profile. Downloaded files are separate from the encrypted
database. The application leaves Telegram Desktop's `tdata` alone.

The live view uses a chat list and a conversation pane. Narrow windows show
one pane at a time. Click the chat title for a profile with the name, avatar,
status and chat ID. Private profiles also show the bio and first profile
track when available. Click the track to play it. Click a pinned message
or a quoted reply to jump to the original. Press **Ctrl+F** to search chats.
Search starts as you
type. **Esc** closes the menu, profile, search or current chat. Use the menu
above the chat list to sign out.

Scrolling requests additional chats and history. The down arrow jumps to
recent messages. The view keeps up to 1000 messages from the selected chat.
It requests small avatars for the active chat and visible rows, with at most
six pending downloads and 64 decoded images in the view cache. TDLib manages
its own disk cache.

Press **Enter** to send, **Shift+Enter** for a new line. The reply arrow
beside a message selects it as a reply target. Esc cancels the reply.
Right-click a message to reply, copy, edit or delete it. The menu shows only
the actions Telegram allows. Editing keeps the unsent draft, and Esc cancels
the edit. Text with formatting must be edited in Telegram Desktop. Deleting
asks whether to remove the message for you or for everyone when both apply.
Plain text drafts and same-chat replies sync via TDLib after a short pause
and on chat changes. Complete formatted or media drafts in Telegram Desktop.

Type an expression followed by `=` and a space to insert the result inline.
Tab or a click on the suggestion applies pending results on multiple lines.
The calculator uses the Rust core, defaults to RUB and can switch to USD.
When a conversion needs rates, the app requests public USD tables from
jsDelivr and CoinGecko. Queries contain no message text or amounts.
TON and GRAM use the same price. The rate cache lasts five minutes.

Open Settings from the menu to switch the menu, settings, call controls, GIF panel,
profile and chat controls to English. Other screens still use Russian. Settings also supports larger message text,
a black background, Ctrl+Enter to send, or disabling chat previews. These
choices are stored in `%LOCALAPPDATA%\KomaruGram\Rust\settings.json`.

While Settings is open, the Windows client samples process memory every
two seconds. Working set and peak refer to the whole process. The DXGI
figures report local and non-local GPU memory for this process on node zero
of each hardware adapter. They can overlap with RAM usage. Frame bytes
count only the viewer's cached images. GIF decoders and native video players
are counted separately. Playback keeps at most one waiting request.

Run `komaru_desktop.exe --measure-gifs` in a Windows debug build for a local
scroll test. It opens a GPUI window with a simulated chat and 300 saved
animations backed by local JPEG previews. Each of three passes scrolls 100
rows and closes the panel for three seconds. The log shows process and GPU
memory, the highest thumbnail ID observed and the cache and decoder counts.
Exit code 2 means the test missed the end of the list, decoded no thumbnails
or retained entries after closing. The test skips TDLib and network traffic.
It measures preview scrolling only. It does not play full animations.

Choose GIF to browse saved animations. Click an animation to preview it,
then choose Send GIF to send it. The panel loads static thumbnails with
up to four concurrent requests and three decode jobs. It drops offscreen
previews and stops animation playback when its original tile leaves the
viewport. Click an attachment to download it. Photos and animated GIFs
appear in the chat. Windows Media Foundation handles supported audio and
opens video in a separate window. Codec availability varies by system.
Documents can be revealed in Explorer. Esc closes the player.

Use the phone or camera button in a private chat and confirm to start a
call. The incoming bar offers an audio-only answer even for video calls.
The call bar shows elapsed time and the verification emoji from TDLib.
Use its microphone, camera and end controls during a call. The client uses
the default audio devices and the first camera reported by Windows. The ringtone can
be disabled in Settings. The Calls menu shows all or missed calls.

The Rust library [komaru_calls](../komaru_calls) owns the call lifecycle,
signaling queue, media controls and video frame conversion. The desktop
adapter translates TDLib events and requests. TDLib handles authorization,
key agreement and relay configuration. The Rust backend uses WebRTC and
Opus with 48 kHz float audio devices. Calls require protocol 12 or 13 and
a reachable IPv4 candidate or a UDP TURN server. Direct transmission follows
the TDLib P2P setting. Reflector-only sessions without a direct route are
unsupported. Video uses Windows Media Foundation and H.264 baseline with
packetization mode 1. Camera capture accepts NV12 or YUY2 at 640 × 480. Answering
without video leaves capture off. If the camera cannot start, audio continues.

Group calls, screen
sharing, secret chats and registration remain unavailable.

## Synthetic call checks

The optional Cargo feature `synthetic-calls` replaces microphone input with
a quiet 500 Hz tone and camera capture with a moving grayscale pattern.
Received audio is decoded and discarded. The call bar shows `TEST`.
Enabling the feature does not place calls or select a recipient. Using the
normal call controls in a signed-in client can still contact real people.

For an offline check, run this from the desktop crate on Windows.

```powershell
cargo test --locked --no-default-features --features synthetic-calls --lib no_devices_audio_and_video
```

This test connects local endpoints, verifies decoded audio, checks that
audio-only mode sends no video and verifies motion after H.264 decoding.
It uses no profile or Telegram account. To test relay-only transport,
set `KOMARU_TEST_TURN` to an IPv4 loopback TURN server as described in
[komaru_calls](../komaru_calls/README.md).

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

On Windows, prepare TDLib in the same shell first. The video test uses two
Rust endpoints and a synthetic image. It checks encoding, encrypted transport,
decoding and conversion without opening a camera or microphone.
The separate TDLib test creates a temporary profile on the test data center, waits for the
phone number prompt, closes TDLib and removes the temporary profile. It does
not sign in or send messages.

```powershell
cargo test --locked --no-default-features --lib --manifest-path Telegram/rust/komaru_desktop/Cargo.toml -- --include-ignored --test-threads=1 --skip verified_windows_package
```

Set `KOMARU_TEST_PACKAGE` to the directory of a trusted extracted Windows
package to run the separate installation test. It executes both EXEs in a
temporary installation and leaves the source package untouched.

```powershell
cargo test --locked --no-default-features --lib --manifest-path Telegram/rust/komaru_desktop/Cargo.toml verified_windows_package -- --ignored
```
