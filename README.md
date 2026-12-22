# rust-audio-forge

[Tiếng Việt](README.vi.md)

The Rust side of audio-forge, an audio tool that runs in the visitor's browser: files never leave the device.

- `crates/core`: what a file holds (container, codec, sample rate, channels, duration). Pure Rust, no C, no unsafe.
- `crates/wasm`: the browser package over `core`. Files are read in pieces through a JavaScript callback.
- [`wasm-mp3`](wasm-mp3/README.md): the MP3 encoder, LAME (LGPL) built as a separate wasm file.

Status: early. Conversion to WAV, FLAC, Opus and MP3 works; stem splitting is not written yet.

## Build

```sh
cargo test
wasm-pack test --node crates/wasm
wasm-pack build crates/wasm --target web --release
```

## Licence

MIT, Copyright Vu Van Ha. LAME, built by `wasm-mp3`, is under the GNU LGPL.
