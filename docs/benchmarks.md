# Benchmarks

Only measured numbers, with the command that gives them.

## Size of the wasm package

Measured 2026-12-22 (rustc 1.100.1, wasm-pack 0.15.1, `-O3`, LTO), with everything up to the Convert
tab: decoding, resampling, loudness, WAV, FLAC and Ogg Opus writing.

| File | Bytes | gzip -9 |
|---|---|---|
| `audio_forge_wasm_bg.wasm` | 1,302,473 | 574,602 |

```sh
wasm-pack build crates/wasm --target web --release
wc -c < crates/wasm/pkg/audio_forge_wasm_bg.wasm
gzip -9 -c crates/wasm/pkg/audio_forge_wasm_bg.wasm | wc -c
```

Speed has not been measured.
