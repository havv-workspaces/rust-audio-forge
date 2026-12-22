// node --test wasm-mp3/lame.test.mjs (after `node wasm-mp3/build.mjs`)
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const module = new WebAssembly.Module(readFileSync(new URL("./pkg/lame.wasm", import.meta.url)));

function open() {
  const stub = { fd_seek: () => 70, fd_write: () => 0, proc_exit: () => assert.fail("proc_exit"), random_get: () => 0 };
  const x = new WebAssembly.Instance(module, { wasi_snapshot_preview1: stub }).exports;
  x._initialize();
  return x;
}

/** Length of the MPEG-1 layer III frame at `at`. */
const frameLength = (file, at, kbps, rate) => Math.floor((144_000 * kbps) / rate) + ((file[at + 2] >> 1) & 1);

test("imports only the four WASI functions the web app stubs", () => {
  const names = WebAssembly.Module.imports(module).map((i) => `${i.module}.${i.name}`);
  assert.deepEqual(names.sort(), ["fd_seek", "fd_write", "proc_exit", "random_get"].map((n) => `wasi_snapshot_preview1.${n}`));
});

test("encodes at the input rate and gives the tag frame to write over the first one", () => {
  const x = open();
  const rate = 48_000;
  const enc = x.enc_new(rate, 2, 96);
  assert.notEqual(enc, 0);
  const pcm = x.malloc(rate * 2 * 4);
  const out = x.malloc(65_536);
  new Float32Array(x.memory.buffer, pcm, rate * 2).forEach((_, i, a) => (a[i] = 0.5 * Math.sin(i / 20)));
  const parts = [];
  const take = (n) => {
    assert.ok(n >= 0, `lame ${n}`);
    parts.push(Buffer.from(new Uint8Array(x.memory.buffer, out, n).slice()));
  };
  take(x.enc_encode(enc, pcm, rate, out, 65_536));
  take(x.enc_flush(enc, out, 65_536));
  const file = Buffer.concat(parts);
  const size = x.enc_tag(enc, out, 65_536);
  const tag = Buffer.from(new Uint8Array(x.memory.buffer, out, size).slice());
  // MPEG-1 layer III, 96 kbit/s, 48 kHz
  assert.deepEqual([file[0], file[1] & 0xfe, file[2] & 0xfc], [0xff, 0xfa, 0x74]);
  assert.equal(size, frameLength(file, 0, 96, rate));
  assert.ok(tag.includes("Info"));
  x.enc_free(enc);
});

test("refuses a rate MPEG audio cannot carry", () => {
  assert.equal(open().enc_new(96_000, 2, 128), 0);
});

test("refuses anything but mono and stereo", () => {
  const x = open();
  assert.equal(x.enc_new(48_000, 0, 128), 0);
  assert.equal(x.enc_new(48_000, 6, 128), 0);
});
