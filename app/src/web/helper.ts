// One thread of the engine (see crew.ts). It works out numbers only: files, the
// assistant and new threads are for the engine itself.
import { ConsoleStdout, OpenFile, File as Plain, WASI } from '@bjorn3/browser_wasi_shim';
import { Board, type Task } from './crew';

onmessage = ({ data }: MessageEvent<Task>) => {
  const board = new Board(data.board);
  const say = () => ConsoleStdout.lineBuffered((line) => console.warn(line));
  const wasi = new WASI([], [], [new OpenFile(new Plain([])), say(), say()], { debug: false });
  const none = () => 0;
  try {
    const instance = new WebAssembly.Instance(data.module, {
      env: { memory: data.memory },
      wasi: { 'thread-spawn': () => -1 },
      wasi_snapshot_preview1: wasi.wasiImport,
      page: {
        progress: board.progress,
        failed: (at: number, length: number) => board.fail(new TextDecoder().decode(new Uint8Array(data.memory.buffer).slice(at >>> 0, (at >>> 0) + length))),
        news: none, ask: none, forget: none, fetch: none, fetched_length: none, fetched: none,
      },
    });
    (wasi as unknown as { inst: unknown }).inst = instance;
    (instance.exports.wasi_thread_start as (thread: number, start: number) => void)(data.thread, data.start);
  } catch (e) {
    // The engine would wait for this one for ever, so the page has to end it.
    board.fail(String(e));
  }
};
postMessage('ready');
