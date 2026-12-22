# rust-audio-forge

[Tiếng Việt](README.vi.md)

The Rust side of audio-forge, an audio tool that runs in the visitor's browser: files never leave the device.

- `crates/core`: what a file holds (container, codec, sample rate, channels, duration). Pure Rust, no C, no unsafe.
- `crates/wasm`: the browser package over `core`. Files are read in pieces through a JavaScript callback.
- [`wasm-mp3`](wasm-mp3/README.md): the MP3 encoder, LAME (LGPL) built as a separate wasm file.
- `crates/stats` and `crates/worker`: the optional anonymous counter (`POST /api/events`) as a Cloudflare Worker over D1. It keeps only the source format, the target format and whether it worked, per day; rows older than 7 days are deleted once a day.

Status: early. Conversion to WAV, FLAC, Opus and MP3 works; stem splitting is not written yet.

## Build

```sh
cargo test
wasm-pack test --node crates/wasm
wasm-pack build crates/wasm --target web --release
```

The Worker, run locally only (needs `worker-build` 0.9.0 and `wrangler` 4; the deploy config lives in the web repo):

```sh
wrangler d1 migrations apply audio-forge --local
wrangler dev --local --port 8798 --test-scheduled
node scripts/smoke-worker.mjs http://127.0.0.1:8798   # in another shell
```

## Licence

MIT, Copyright Vu Van Ha. LAME, built by `wasm-mp3`, is under the GNU LGPL.
