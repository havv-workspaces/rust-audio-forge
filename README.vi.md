# rust-audio-forge

[English](README.md)

Phần Rust của audio-forge, công cụ âm thanh chạy trong trình duyệt của người dùng: tệp không rời khỏi máy.

- `crates/core`: tệp chứa gì (định dạng, codec, tần số lấy mẫu, số kênh, thời lượng). Rust thuần, không C, không unsafe.
- `crates/wasm`: gói cho trình duyệt trên `core`. Tệp được đọc từng phần qua một hàm JavaScript.
- [`wasm-mp3`](wasm-mp3/README.md): bộ mã hoá MP3, LAME (LGPL) build thành tệp wasm riêng.
- `crates/stats` và `crates/worker`: bộ đếm ẩn danh tuỳ chọn (`POST /api/events`) là Cloudflare Worker trên D1. Chỉ giữ định dạng nguồn, định dạng đích và thành công hay không, theo ngày; dòng cũ hơn 7 ngày được xoá mỗi ngày một lần.

Trạng thái: mới bắt đầu. Đã chuyển đổi sang WAV, FLAC, Opus và MP3; chưa tách stem.

## Build

```sh
cargo test
wasm-pack test --node crates/wasm
wasm-pack build crates/wasm --target web --release
```

Worker, chỉ chạy local (cần `worker-build` 0.9.0 và `wrangler` 4; cấu hình deploy nằm ở repo web):

```sh
wrangler d1 migrations apply audio-forge --local
wrangler dev --local --port 8798 --test-scheduled
node scripts/smoke-worker.mjs http://127.0.0.1:8798   # ở terminal khác
```

## Giấy phép

MIT, Copyright Vu Van Ha. LAME, do `wasm-mp3` build, theo GNU LGPL.
