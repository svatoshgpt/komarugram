# komaru_calls

This Rust library manages one-to-one call state and video frames. It forbids unsafe code in this crate.
On Windows the media backend uses str0m for WebRTC, sctp-proto for signaling,
turn-client-proto for UDP relays, CPAL for devices and opus-rs for audio.
Media state travels as text on the ordered WebRTC data channel named
`data` on stream zero. The caller opens the channel. Both endpoints send
their current state when it opens, including any earlier mute or camera change.
The local network tests use synthetic media and require no account or devices.

Start an outgoing or incoming `Call` and call `prepared` when the backend
is ready. Feed signaling events through `update`. For outgoing calls,
`bind` selects the server-assigned call ID and replays its pending events.
A terminal result clears queued commands. Check the call ticket before
delivering asynchronous callbacks to a replacement call.

Drain `take_commands` on the application side and run `Backend::execute`
on the media worker. Send device confirmations back through `media`.
The backend owns the connection and releases it on drop. The desktop
client supplies the Telegram adapter and Windows Media Foundation codecs and capture.
The integration test in `tests/backend.rs` uses an in-memory backend.

`video::channel` keeps the latest accepted I420 frame, with at most
20 submissions per second. Convert the received frame to BGRA outside the
capture callback. The rotation argument is a count of clockwise quarter
turns.

Run the standalone suite from this directory with `cargo test --locked`.

## Local voice checks on Windows

Run `cargo test --locked` for direct UDP, signaling, mute and codec checks.
For relay coverage, start a loopback-only UDP TURN server with username
`user`, password `pass` and loopback relay addresses. Set
`KOMARU_TEST_TURN` to its IPv4 socket address and run
`cargo test --locked --lib localhost_relay_only_voice -- --ignored`.
Both endpoints disable direct transport. The test checks receipt of Opus
packets in both directions. It does not open audio devices or contact Telegram.
