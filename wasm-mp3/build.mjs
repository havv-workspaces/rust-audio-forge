// Builds pkg/lame.wasm from the pinned LAME source. Needs wasi-sdk (WASI_SDK_PATH) and wasm-opt
// (WASM_OPT, or the copy wasm-pack keeps in %LOCALAPPDATA%).
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const URL_ = "https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz";
const SHA256 = "ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e";
const EXPORTS = ["enc_new", "enc_encode", "enc_flush", "enc_tag", "enc_free", "malloc", "free"];

const here = dirname(fileURLToPath(import.meta.url));
const cache = join(here, ".cache");
const pkg = join(here, "pkg");

function fail(message) {
  console.error(`wasm-mp3: ${message}`);
  process.exit(1);
}

const exe = process.platform === "win32" ? ".exe" : "";
const sdk = process.env.WASI_SDK_PATH;
if (!sdk) fail("set WASI_SDK_PATH to a wasi-sdk 35.0 folder (https://github.com/WebAssembly/wasi-sdk/releases/tag/wasi-sdk-35)");

function wasmOpt() {
  if (process.env.WASM_OPT) return process.env.WASM_OPT;
  // never relative to the current folder: what is found there gets run
  const root = process.env.LOCALAPPDATA ? join(process.env.LOCALAPPDATA, ".wasm-pack") : "";
  const found = existsSync(root) ? readdirSync(root).find((d) => d.startsWith("wasm-opt-")) : undefined;
  return found ? join(root, found, "bin", `wasm-opt${exe}`) : fail("set WASM_OPT to the wasm-opt executable");
}
const opt = wasmOpt();

async function source() {
  const archive = join(cache, "lame-3.100.tar.gz");
  if (!existsSync(archive)) {
    const response = await fetch(URL_);
    if (!response.ok) fail(`download failed: ${response.status}`);
    mkdirSync(cache, { recursive: true });
    writeFileSync(archive, Buffer.from(await response.arrayBuffer()));
  }
  const sum = createHash("sha256").update(readFileSync(archive)).digest("hex");
  if (sum !== SHA256) fail(`${archive} has sha256 ${sum}, not the pinned one; delete it and run again`);
  const dir = join(cache, "lame-3.100");
  rmSync(dir, { recursive: true, force: true });
  // relative names: the GNU tar of Git Bash takes "C:" for a remote host
  execFileSync("tar", ["-xzf", "lame-3.100.tar.gz"], { cwd: cache, stdio: "inherit" });
  return dir;
}

const src = await source();
mkdirSync(pkg, { recursive: true });
const out = join(pkg, "lame.wasm");
const lib = join(src, "libmp3lame");
execFileSync(
  join(sdk, "bin", `clang${exe}`),
  [
    "--target=wasm32-wasip1", "-Oz", "-flto", "-w", "-mexec-model=reactor", "-DHAVE_CONFIG_H", "-DNDEBUG",
    // no build path in the output, so that two machines get the same bytes
    `-ffile-prefix-map=${src}=lame`, `-I${here}`, `-I${join(src, "include")}`, `-I${lib}`,
    ...readdirSync(lib).filter((f) => f.endsWith(".c")).sort().map((f) => join(lib, f)),
    join(here, "wrap.c"), "-lm", ...EXPORTS.map((name) => `-Wl,--export=${name}`), "-Wl,--strip-all", "-o", out,
  ],
  { stdio: "inherit" },
);
const features = ["bulk-memory", "bulk-memory-opt", "sign-ext", "mutable-globals", "nontrapping-float-to-int", "multivalue", "reference-types", "call-indirect-overlong"];
execFileSync(opt, ["-Oz", ...features.map((f) => `--enable-${f}`), out, "-o", out], { stdio: "inherit" });
copyFileSync(join(src, "COPYING"), join(pkg, "COPYING"));
const bytes = readFileSync(out);
console.log(`lame.wasm ${bytes.length} bytes, sha256 ${createHash("sha256").update(bytes).digest("hex")}`);
