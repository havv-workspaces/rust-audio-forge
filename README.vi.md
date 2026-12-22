# rust-audio-forge

[English](README.md)

Phần Rust của audio-forge, công cụ âm thanh chạy trong trình duyệt của người dùng: tệp không rời khỏi máy.

- `crates/core`: tệp chứa gì (định dạng, codec, tần số lấy mẫu, số kênh, thời lượng). Rust thuần, không C, không unsafe.
- `crates/wasm`: gói cho trình duyệt trên `core`. Tệp được đọc từng phần qua một hàm JavaScript.

Trạng thái: mới bắt đầu. Đã nhận dạng được tệp, chưa chuyển đổi.

## Build

```sh
cargo test
wasm-pack test --node crates/wasm
wasm-pack build crates/wasm --target web --release
```

## Giấy phép

MIT, Copyright Vu Van Ha.
