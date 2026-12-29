// Projects that the browser keeps between visits, in its own storage on this
// computer. The page lists and removes them, and the worker reads and writes.

export interface Kept { path: string; bytes: number; changed: number }

let opened: Promise<IDBDatabase> | undefined;
const database = () => (opened ??= new Promise((done, failed) => {
  const asked = indexedDB.open('zds-studio', 1);
  asked.onupgradeneeded = () => {
    // Apart, so that listing them does not touch the files.
    asked.result.createObjectStore('about', { keyPath: 'path' });
    asked.result.createObjectStore('files');
  };
  asked.onsuccess = () => done(asked.result);
  asked.onerror = () => { opened = undefined; failed(asked.error); };
}));

/** Does something with both tables, wholly or not at all. */
async function change<T>(mode: IDBTransactionMode, work: (about: IDBObjectStore, files: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const step = (await database()).transaction(['about', 'files'], mode);
  return new Promise((done, failed) => {
    const asked = work(step.objectStore('about'), step.objectStore('files'));
    step.oncomplete = () => done(asked.result);
    // An unfinished request does not even let its error be read.
    step.onabort = step.onerror = () => failed((step.error ?? (asked.readyState === 'done' ? asked.error : null)) ?? new Error('the browser stopped storing'));
  });
}

/** The project changed last comes first. */
export const list = async () => (await change<Kept[]>('readonly', (about) => about.getAll())).sort((a, b) => b.changed - a.changed);

export async function read(path: string): Promise<Uint8Array | undefined> {
  const found = await change<Blob | undefined>('readonly', (_, files) => files.get(path));
  return found && new Uint8Array(await found.arrayBuffer());
}

/** Copies the bytes at once, so they may change afterwards. */
export function write(path: string, data: Uint8Array) {
  const file = new Blob([data as Uint8Array<ArrayBuffer>]);
  return change('readwrite', (about, files) => {
    files.put(file, path);
    return about.put({ path, bytes: file.size, changed: Date.now() } satisfies Kept);
  });
}

export const remove = (path: string) => change('readwrite', (about, files) => {
  files.delete(path);
  return about.delete(path);
});
