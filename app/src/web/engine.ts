// Runs the engine (crates/zds-web) on files in memory.
import { ConsoleStdout, OpenFile, File as Plain, WASI } from '@bjorn3/browser_wasi_shim';
import { Files } from './files';

interface Exports extends Record<string, unknown> {
  memory: WebAssembly.Memory;
  /** Only from newer versions of Rust, in place of `start`. */
  _initialize?(): void;
  start(): void;
  room(which: number, length: number): number;
  call(): number;
  answer(): number;
}

/** The engine stopped for good, and has to be started again. */
export class Stopped extends Error {}

export class Engine {
  private exports: Exports;
  private why = '';

  constructor(module: WebAssembly.Module, files: Files, onprogress: (finished: number, planned: number) => void) {
    const say = () => ConsoleStdout.lineBuffered((line) => console.warn(line));
    const wasi = new WASI([], [], [new OpenFile(new Plain([])), say(), say(), files.open()], { debug: false });
    const instance = new WebAssembly.Instance(module, {
      wasi_snapshot_preview1: wasi.wasiImport,
      page: {
        progress: onprogress,
        failed: (at: number, length: number) => { this.why = this.text(at, length); },
      },
    });
    this.exports = instance.exports as Exports;
    wasi.initialize(instance as Parameters<WASI['initialize']>[0]);
    if (!this.exports._initialize) this.exports.start();
  }

  /** Runs a command. The answer is JSON; what went wrong is thrown as text. */
  call(name: string, given: unknown): string {
    let length: number;
    try {
      [name, JSON.stringify(given)].forEach((text, which) => {
        const bytes = new TextEncoder().encode(text);
        // Making room can move the memory, so it is looked up afterwards.
        const at = this.exports.room(which, bytes.length) >>> 0;
        new Uint8Array(this.exports.memory.buffer).set(bytes, at);
      });
      length = this.exports.call();
    } catch (e) {
      throw new Stopped(this.why || String(e));
    }
    const answer = this.text(this.exports.answer(), Math.abs(length));
    if (length < 0) throw answer;
    return answer;
  }

  private text(at: number, length: number) {
    return new TextDecoder().decode(new Uint8Array(this.exports.memory.buffer, at >>> 0, length));
  }
}
