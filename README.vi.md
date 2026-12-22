# rust-audio-forge

[English](README.md)

Phần Rust của audio-forge, công cụ âm thanh chạy trong trình duyệt của người dùng: tệp không rời khỏi máy.

- `crates/core`: tệp chứa gì (định dạng, codec, tần số lấy mẫu, số kênh, thời lượng). Rust thuần, không C, không unsafe.
- `crates/wasm`: gói cho trình duyệt trên `core`. Tệp được đọc từng phần qua một hàm JavaScript.
- [`wasm-mp3`](wasm-mp3/README.md): bộ mã hoá MP3, LAME (LGPL) build thành tệp wasm riêng.

Trạng thái: mới bắt đầu. Đã chuyển đổi sang WAV, FLAC, Opus và MP3; chưa tách stem.

## Build

```sh
cargo test
wasm-pack test --node crates/wasm
wasm-pack build crates/wasm --target web --release
```

## Giấy phép

MIT, Copyright Vu Van Ha. LAME, do `wasm-mp3` build, theo GNU LGPL.
