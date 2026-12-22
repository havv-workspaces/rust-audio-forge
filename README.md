# rust-audio-forge

[Tiếng Việt](README.vi.md)

The Rust side of audio-forge, an audio tool that runs in the visitor's browser: files never leave the device.

- `crates/core`: what a file holds (container, codec, sample rate, channels, duration). Pure Rust, no C, no unsafe.
- `crates/wasm`: the browser package over `core`. Files are read in pieces through a JavaScript callback.

Status: early. It identifies files; conversion is not written yet.

## Build

```sh
cargo test
wasm-pack test --node crates/wasm
wasm-pack build crates/wasm --target web --release
```

## Licence

MIT, Copyright Vu Van Ha.
