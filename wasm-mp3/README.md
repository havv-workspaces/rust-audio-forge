# wasm-mp3: LAME as its own wasm file

`lame.wasm` is LAME 3.100 (GNU LGPL) with the small wrapper in `wrap.c`, built by `build.mjs`. It is kept apart
from the MIT code so that it can be rebuilt or replaced on its own; the web app fetches it only for MP3 output.

- Source: <https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz>, sha256 `ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e` (checked by the script).
- Toolchain: [wasi-sdk 35.0](https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-35) and `wasm-opt`.
- Licence: `build.mjs` copies LAME's `COPYING` next to the wasm.

```sh
WASI_SDK_PATH=<wasi-sdk folder> node wasm-mp3/build.mjs
node --test wasm-mp3/lame.test.mjs
```
