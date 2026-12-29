// Runs the engine (crates/zds-web) on files in memory.
import { ConsoleStdout, OpenFile, File as Plain, WASI } from '@bjorn3/browser_wasi_shim';
import type { Crew } from './crew';
import { Files } from './files';
import type { Request } from './outside';

interface Exports extends Record<string, unknown> {
  memory: WebAssembly.Memory;
  /** Only from newer versions of Rust, in place of `start`. */
  _initialize?(): void;
  start(): void;
  room(which: number, length: number): number;
  call(): number;
  answer(): number;
}

/** What the assistant needs. Without it, there is none. */
export interface Outside {
  news(what: unknown): void;
  ask(request: Request): number;
  forget(number: number): void;
  get(what: { url: string; form: string | null }): [status: number, data: Uint8Array];
}

/** The engine stopped for good, and has to be started again. */
export class Stopped extends Error {}

export class Engine {
  private exports: Exports;
  private why = '';

  constructor(module: WebAssembly.Module, files: Files, onprogress: (finished: number, planned: number) => void, outside?: Outside, private crew?: Crew) {
    const say = () => ConsoleStdout.lineBuffered((line) => console.warn(line));
    const wasi = new WASI([], crew ? [`RAYON_NUM_THREADS=${crew.size}`] : [], [new OpenFile(new Plain([])), say(), say(), files.open()], { debug: false });
    const given = (at: number, length: number) => JSON.parse(this.text(at, length));
    let got = new Uint8Array();
    const instance = new WebAssembly.Instance(module, {
      ...(crew && { env: { memory: crew.memory }, wasi: { 'thread-spawn': (start: number) => crew.spawn(module, start) } }),
      wasi_snapshot_preview1: wasi.wasiImport,
      page: {
        progress: crew ? crew.board.progress : onprogress,
        failed: (at: number, length: number) => { this.why = this.text(at, length); },
        news: (at: number, length: number) => outside?.news(given(at, length)),
        ask: (at: number, length: number) => outside?.ask(given(at, length)) ?? 0,
        forget: (number: number) => outside?.forget(number),
        fetch: (at: number, length: number) => {
          const [status, data] = outside?.get(given(at, length)) ?? [0, new Uint8Array()];
          got = data as Uint8Array<ArrayBuffer>;
          return status;
        },
        fetched_length: () => got.length,
        fetched: (to: number) => {
          new Uint8Array(this.exports.memory.buffer).set(got, to >>> 0);
          got = new Uint8Array();
        },
      },
    });
    this.exports = instance.exports as Exports;
    wasi.initialize(instance as Parameters<WASI['initialize']>[0]);
    if (!this.exports._initialize) this.exports.start();
  }

  /** Runs a command. The answer is JSON; what went wrong is thrown as text. */
  call(name: string, given: unknown): string {
    let length: number;
    this.crew?.board.clear();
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
    // Text cannot be read from shared memory, so it is copied.
    return new TextDecoder().decode(new Uint8Array(this.exports.memory.buffer).slice(at >>> 0, (at >>> 0) + length));
  }
}
