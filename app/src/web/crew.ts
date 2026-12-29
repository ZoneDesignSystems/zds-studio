// Workers that help the engine, one for each processor core. They run the same
// module on the same memory, which only the build with threads can do. Browsers
// allow this only if the page is isolated from others (see isolate.js).

/** Pages of 64 kB, as in crates/zds-web/build.rs. */
const LEAST = 1024;
const MOST = [65536, 32768, 16384];

/** The largest memory that this browser lets workers share. Some phones allow less than others. */
export function shared(): WebAssembly.Memory | undefined {
  for (const maximum of MOST) {
    try {
      return new WebAssembly.Memory({ initial: LEAST, maximum, shared: true });
    } catch { /* less, then */ }
  }
}

/**
 * Where the engine and its helpers write how far they are, and why one stopped.
 * The page reads it, because the engine hears and tells nothing while it works.
 */
export class Board {
  private numbers: Int32Array;
  private text: Uint8Array;
  constructor(readonly buffer = new SharedArrayBuffer(1024)) {
    this.numbers = new Int32Array(buffer, 0, 4);
    this.text = new Uint8Array(buffer, 16);
  }
  clear() {
    [0, 1, 2].forEach((at) => Atomics.store(this.numbers, at, 0));
  }
  progress = (finished: number, planned: number) => {
    Atomics.store(this.numbers, 1, planned);
    Atomics.store(this.numbers, 0, finished);
  };
  get steps(): [number, number] {
    return [Atomics.load(this.numbers, 0), Atomics.load(this.numbers, 1)];
  }
  /** Only the first reason counts; others follow from it. */
  fail(why: string) {
    const { written } = new TextEncoder().encodeInto(why, new Uint8Array(this.text.length));
    if (Atomics.load(this.numbers, 2)) return;
    this.text.set(new TextEncoder().encode(why).subarray(0, written));
    Atomics.compareExchange(this.numbers, 2, 0, Math.max(1, written));
  }
  get failure(): string | undefined {
    const length = Atomics.load(this.numbers, 2);
    return length ? new TextDecoder().decode(this.text.slice(0, length)) : undefined;
  }
}

/** What a helper is given, once. */
export interface Task { module: WebAssembly.Module; memory: WebAssembly.Memory; board: SharedArrayBuffer; thread: number; start: number }

export class Crew {
  private idle: Worker[];
  private threads = 0;
  private constructor(private all: Worker[], readonly memory: WebAssembly.Memory, readonly board: Board) {
    this.idle = [...all];
  }

  /** They have to be there before the engine works, since nothing can be loaded meanwhile. */
  static async gather(size: number, board: Board) {
    const memory = shared();
    if (!memory) throw new Error('no memory to share');
    const all: Worker[] = [];
    try {
      await Promise.all(Array.from({ length: size }, () => new Promise<void>((ready, failed) => {
        const helper = new Worker(new URL('./helper.ts', import.meta.url), { type: 'module' });
        all.push(helper);
        helper.onmessage = () => ready();
        helper.onerror = (e) => {
          // Otherwise the page hears of it too, and takes the whole engine for broken.
          e.preventDefault?.();
          failed(new Error(`a helper could not start: ${e.message ?? ''}`));
        };
        setTimeout(() => failed(new Error('a helper takes too long to start')), 20_000);
      })));
    } catch (e) {
      all.forEach((helper) => helper.terminate());
      throw e;
    }
    return new Crew(all, memory, board);
  }

  get size() {
    return this.all.length;
  }

  /** Starts a thread, and gives its number, or a negative one if nobody is free. */
  spawn(module: WebAssembly.Module, start: number) {
    const helper = this.idle.pop();
    if (!helper) return -1;
    const thread = ++this.threads;
    helper.postMessage({ module, memory: this.memory, board: this.board.buffer, thread, start } satisfies Task);
    return thread;
  }

  end() {
    this.all.forEach((helper) => helper.terminate());
  }
}
