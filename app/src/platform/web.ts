// What the window needs, in a browser. The engine runs in a worker on files in
// memory: files that are opened are copied there, and what is saved comes back
// as a download. Nothing is sent anywhere.
import type { Answer, Work } from '../web/worker';
import wasmUrl from '../web/zds_web.wasm?url';

export const web: boolean = true;

interface Asked { work: Work & { id: number }; done: (answer: unknown) => void; failed: (problem: string) => void }

/** Commands that can be stopped, and then answer nothing. */
const LONG = new Set(['run', 'explore', 'count', 'study', 'borders', 'distance_model', 'compare_scales']);
/** Commands whose results are lost if they are not saved. */
const CHANGES = new Set(['create_project', 'add_fields', 'add_flows', 'edit_link', 'import_links', 'remove_fields', 'remove_flows', 'run', 'explore', 'study', 'compare_scales']);

const module = fetch(wasmUrl).then(async (answer) => {
  if (!answer.ok) throw new Error(`the engine could not be downloaded (${answer.status})`);
  return WebAssembly.compile(await answer.arrayBuffer());
});
module.catch(() => {});

/** In the order in which the worker answers them. */
const asked = new Map<number, Asked>();
let last = 0;
let worker: Promise<Worker> | undefined;
let steps: [number, number] = [0, 0];
/** The project as it was before the command that is running, if that is long. */
let kept: { id: number; path: string; data: Uint8Array } | undefined;
let stopping = false;
/** The indicators shown last, which later commands save. */
let shown: Work | undefined;
let unsaved = false;

function start(first: Work[], files: [string, Uint8Array][]) {
  return module.then((module) => {
    const made = new Worker(new URL('../web/worker.ts', import.meta.url), { type: 'module' });
    made.onmessage = (event: MessageEvent<Answer>) => hear(event.data);
    made.onerror = (event) => {
      const problem = `The engine could not run in this browser: ${event.message}`;
      asked.forEach((a) => a.failed(problem));
      asked.clear();
    };
    made.postMessage({ module, demos: new URL('demo/', document.baseURI).href, files, first });
    return made;
  });
}

function hear(answer: Answer) {
  if ('steps' in answer) steps = answer.steps;
  else if ('kept' in answer) {
    kept = answer.kept;
    if (stopping) stop();
  } else {
    const found = asked.get(answer.id);
    if (!found) return;
    asked.delete(answer.id);
    answer.files?.forEach(([name, data]) => download(name, data));
    if (answer.problem !== undefined) return found.failed(answer.problem);
    const { name } = found.work;
    if (CHANGES.has(name)) unsaved = true;
    if (name === 'copy_project' || name === 'open_project' || name === 'create_demo') unsaved = false;
    if (name === 'migration') shown = { name, given: found.work.given };
    found.done(JSON.parse(answer.answer!));
  }
}

function ask<T>(work: Work): Promise<T> {
  return new Promise((done, failed) => {
    const id = ++last;
    if (LONG.has(work.name)) steps = [0, 0];
    asked.set(id, { work: { ...work, long: LONG.has(work.name), id }, done: done as (answer: unknown) => void, failed });
    worker ??= start([], []);
    const mine = worker;
    mine.then(
      // A new worker was given everything that was still open.
      (w) => { if (worker === mine) w.postMessage(asked.get(id)?.work); },
      (e) => { asked.delete(id); failed(String(e)); },
    );
  });
}

/** What was wrong with chosen files, by the place that was given for them. */
const unusable = new Map<unknown, string>();

export const engine = <T>(name: string, given: Record<string, unknown> = {}) => {
  const problem = unusable.get(given.path);
  // Workers cannot be given the reactive lists of the window.
  return problem ? Promise.reject<T>(problem) : ask<T>({ name, given: JSON.parse(JSON.stringify(given)) });
};

export const progress = async () => steps;

/** Ends the worker, since it hears nothing while it works, and starts another with the project as it was. */
function stop() {
  const running = asked.values().next().value;
  if (!running || kept?.id !== running.work.id) return;
  stopping = false;
  asked.delete(running.work.id);
  worker!.then((w) => w.terminate());
  const again: Work[] = [{ name: 'open_project', given: { path: kept.path } }];
  if (shown) again.push(shown);
  const fresh = start(again, [[kept.path, kept.data]]);
  worker = fresh;
  kept = undefined;
  // Later ones find the new worker themselves.
  const waiting = [...asked.values()];
  fresh.then((w) => waiting.forEach((a) => w.postMessage(a.work)));
  running.done(null);
}

export async function cancel() {
  const running = asked.values().next().value;
  if (!running || !running.work.long) return;
  // The copy of the project comes right after the command starts.
  if (kept?.id === running.work.id) stop();
  else stopping = true;
}

export const openManual = async () => void window.open(new URL('guide/', document.baseURI), '_blank', 'noopener');

export const showTheme = (_: 'dark' | 'light') => {};

function download(name: string, data: Uint8Array) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([data as Uint8Array<ArrayBuffer>]));
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

interface Filter { name: string; extensions: string[] }

const safe = (name: string) => name.replace(/[\\/:*?"<>|]/g, '_');
let folders = 0;

/** Projects stay in memory until they are exported. */
export const saveProject = async (_: string, name: string): Promise<string | null> => `/projects/${++folders}/${safe(name)}`;

/** What is written there is downloaded when the command is done. */
export const save = async ({ defaultPath }: { title?: string; defaultPath: string; filters?: Filter[] }): Promise<string | null> => `/out/${safe(defaultPath)}`;

/** Other parts of a shapefile, which have to be chosen with it. */
const PARTS = ['dbf', 'shx', 'prj', 'cpg'];

/** Lets the person choose a file, and gives its place in memory. */
export async function open({ filters }: { title?: string; filters: Filter[] }): Promise<string | null> {
  const wanted = filters.flatMap((f) => f.extensions);
  const shapes = wanted.includes('shp');
  const input = document.createElement('input');
  input.type = 'file';
  input.multiple = shapes;
  input.accept = [...wanted, ...(shapes ? [...PARTS, 'zip'] : [])].map((e) => `.${e}`).join();
  const chosen = await new Promise<File[]>((done) => {
    input.onchange = () => done([...(input.files ?? [])]);
    input.oncancel = () => done([]);
    input.click();
  });
  if (!chosen.length) return null;
  const files = await Promise.all(chosen.map(async (f): Promise<[string, Uint8Array]> => [f.name, new Uint8Array(await f.arrayBuffer())]));
  const folder = `/${wanted.includes('gpkg') ? 'projects' : 'in'}/${++folders}`;
  try {
    return await ask<string>({ name: '', given: {}, chosen: { folder, files, wanted } });
  } catch (e) {
    // On the desktop choosing never fails, so it is said when the file is read.
    const path = `${folder}/${chosen[0].name}`;
    unusable.set(path, String(e));
    return path;
  }
}

addEventListener('beforeunload', (event) => {
  if (unsaved || asked.size) event.preventDefault();
});

// The assistant is not in the web version yet.
export class Channel<T> { onmessage: (message: T) => void = () => {}; }
export const invoke = <T>(name: string, _?: Record<string, unknown>): Promise<T> => Promise.reject(`${name} is only in the desktop app`);
