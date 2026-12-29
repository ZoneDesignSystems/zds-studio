// Builds the engine for the web version and puts it, the demos, the guide and
// the manual where the page finds them.
//   npm run engine             smallest and fastest, takes minutes
//   npm run engine -- quick    for trying things out
//
// There are two: one with threads, for browsers that let the page use several
// processor cores, and one without.
//
// Needs Python with Pillow for the guide (npm run guide), clang, `rustup target add wasm32-wasip1 wasm32-wasip1-threads`, and WASI_SYSROOT: the folder
// of the wasi-sysroot from https://github.com/WebAssembly/wasi-sdk/releases
// Use Rust 1.94.1: with 1.101 the engine with threads cannot be linked.
import { execFileSync, spawn } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';

const app = join(dirname(fileURLToPath(import.meta.url)), '..');
const root = join(app, '..');
const sysroot = process.env.WASI_SYSROOT?.replaceAll('\\', '/');
if (!sysroot || !existsSync(sysroot)) throw new Error('Set WASI_SYSROOT to the folder of the wasi-sysroot; see the top of this script.');
const profile = process.argv[2] === 'quick' ? 'release' : 'web';
const llvm = process.platform === 'win32' ? 'C:/PROGRA~1/LLVM/bin/' : '';
// SQLite cannot find a folder for its temporary files, and all files are in memory anyway.
const build = (target, flags, name) => new Promise((done, failed) => {
  const at = target.replaceAll('-', '_');
  spawn('cargo', ['build', '-p', 'zds-web', '--profile', profile, '--target', target], {
    cwd: root, stdio: 'inherit',
    env: { [`CC_${at}`]: `${llvm}clang`, [`AR_${at}`]: `${llvm}llvm-ar`, [`CFLAGS_${at}`]: `--sysroot=${sysroot}${flags}`, LIBSQLITE3_FLAGS: '-DSQLITE_TEMP_STORE=3', ...process.env },
  }).on('error', failed).on('close', (code) => {
    if (code) return failed(new Error(`cargo failed for ${target}`));
    copyFileSync(join(root, 'target', target, profile, 'zds_web.wasm'), join(app, 'src/web', name));
    done();
  });
});
await Promise.all([build('wasm32-wasip1', '', 'zds_web.wasm'), build('wasm32-wasip1-threads', ' -pthread', 'zds_web_threads.wasm')]);

mkdirSync(join(app, 'web-files'), { recursive: true });
copyFileSync(join(root, 'docs/ZDS_Studio_User_Manual.pdf'), join(app, 'web-files/ZDS_Studio_User_Manual.pdf'));
execFileSync(process.platform === 'win32' ? 'python' : 'python3', [join(root, 'docs/manual/web.py')], { stdio: 'inherit' });
// Public data that their own website does not let the page read.
mkdirSync(join(app, 'web-files/data'), { recursive: true });
copyFileSync(join(app, 'web-data/ONS_moves_2025.xlsx'), join(app, 'web-files/data/ONS_moves_2025.xlsx'));
for (const demo of readdirSync(join(root, 'demo'))) {
  mkdirSync(join(app, 'web-files/demo', demo), { recursive: true });
  for (const name of readdirSync(join(root, 'demo', demo))) {
    const [from, to] = [join(root, 'demo', demo, name), join(app, 'web-files/demo', demo, `${name}.gz`)];
    if (!existsSync(to) || statSync(to).mtimeMs < statSync(from).mtimeMs) writeFileSync(to, gzipSync(readFileSync(from), { level: 9 }));
  }
}
