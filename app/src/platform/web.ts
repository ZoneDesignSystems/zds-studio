// What the window needs, in a browser. The engine runs in a worker on files in
// memory: files that are opened are copied there, and what is saved comes back
// as a download. Nothing is sent anywhere, except by the assistant.
import { Board, shared } from '../web/crew';
import isolator from '../web/isolate.js?url&no-inline';
import { list, remove } from '../web/store';
import type { Answer, Begin, ChatNews, Talk, Work } from '../web/worker';
import wasmUrl from '../web/zds_web.wasm?url';
import threadsUrl from '../web/zds_web_threads.wasm?url';

export const web: boolean = true;

interface Asked { work: Work & { id: number }; done: (answer: unknown) => void; failed: (problem: string) => void }

/** Commands that can be stopped, and then answer nothing. */
const LONG = new Set(['run', 'explore', 'count', 'study', 'borders', 'distance_model', 'compare_scales']);
/** Others that helpers work on. If one of these stops, so must the engine, and the project is needed again. */
const SHARED = new Set(['export', 'migration']);
/** Commands after which the browser keeps the project again. */
const CHANGES = new Set(['create_project', 'add_fields', 'add_flows', 'edit_link', 'import_links', 'set_link_edits', 'remove_fields', 'remove_flows', 'set_flow_population', 'run', 'explore', 'study', 'compare_scales', 'remove_scale']);

/** More need more memory, and leave less for the rest of the computer. */
const MOST_CORES = 8;
/** How far the engine is and whether it stopped, if it has helpers. */
let board: Board | undefined;
let module: Promise<WebAssembly.Module>;

function load(url: string) {
  module = fetch(url).then(async (answer) => {
    if (!answer.ok) throw new Error(`the engine could not be downloaded (${answer.status})`);
    return WebAssembly.compile(await answer.arrayBuffer());
  });
  module.catch(() => {});
}

/** Before the window appears: finds out whether several cores can be used, for which a first visit loads the page again. */
export async function prepare() {
  const cores = navigator.hardwareConcurrency || 1;
  if (cores > 1 && !globalThis.crossOriginIsolated && 'serviceWorker' in navigator && !sessionStorage.getItem('isolated')) {
    try {
      await navigator.serviceWorker.register(isolator, { scope: './' });
      const ready = await Promise.race([navigator.serviceWorker.ready, new Promise((done) => setTimeout(done, 4000))]);
      // Only once: if it does not help, one core has to do.
      sessionStorage.setItem('isolated', 'tried');
      if (ready) {
        location.reload();
        return new Promise<void>(() => {});
      }
    } catch { /* not allowed here, as in some private windows */ }
  }
  if (cores > 1 && globalThis.crossOriginIsolated && shared()) {
    board = new Board();
    setInterval(look, 100);
  }
  load(board ? threadsUrl : wasmUrl);
}

/** Reads the board, since the engine cannot tell anything while it works. */
function look() {
  if (!board) return;
  const why = board.failure;
  if (why !== undefined) return broken(why);
  const [finished, planned] = board.steps;
  if (finished === steps[0] && planned === steps[1]) return;
  steps = [finished, planned];
  if (atWork && step) screen_.onmessage({ ...step, percent: planned ? Math.floor((100 * Math.min(finished, planned)) / planned) : null });
}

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
/** Projects that changed since the browser kept them last. */
const unsaved = new Set<string>();
let notKept: (problem: string) => void = () => {};
/** Lets another tab have the project that is open here. */
let release = () => {};
let held = '';

function start(first: Work[], files: [string, Uint8Array][]): Promise<Worker> {
  board?.clear();
  return module.then((module) => {
    const made = new Worker(new URL('../web/worker.ts', import.meta.url), { type: 'module' });
    made.onmessage = ({ data }: MessageEvent<Answer>) => {
      if (!('alone' in data)) return hear(data);
      // The helpers could not start, so the engine without them takes over.
      console.warn(data.alone);
      made.terminate();
      board = undefined;
      load(wasmUrl);
      const fresh = start(first, files);
      take(fresh);
      fresh.then((w) => talks.forEach(({ message }) => w.postMessage(message)));
    };
    made.onerror = (event) => {
      const problem = `The engine could not run in this browser: ${event.message}`;
      asked.forEach((a) => a.failed(problem));
      asked.clear();
      talks.forEach((t) => t.failed(problem));
      talks.clear();
    };
    const cores = Math.min(navigator.hardwareConcurrency, MOST_CORES);
    made.postMessage({ module, cores, board: board?.buffer, demos: new URL('demo/', document.baseURI).href, files, first } satisfies Begin);
    return made;
  });
}

function hear(answer: Exclude<Answer, { alone: string }>) {
  if ('steps' in answer) steps = answer.steps;
  else if ('kept' in answer) {
    const { id, path, data } = answer.kept;
    if (data) kept = { id, path, data };
    else if (kept) kept.id = id;
    atWork = talks.has(id);
    if (stopping) stop();
  } else if ('stored' in answer) {
    if (answer.stored) notKept(answer.stored);
    else unsaved.delete(answer.path);
  } else if ('chat' in answer) {
    const { chat } = answer;
    step = chat.kind === 'step' && chat.state === 'running' ? chat : undefined;
    if (!step) atWork = false;
    if (chat.kind === 'keep') conversation = chat.state;
    else {
      if (chat.kind === 'project') unsaved.add(chat.path as string);
      screen_.onmessage(chat);
    }
  } else if ('saved' in answer) {
    answer.saved.forEach(([name, data]) => download(name, data));
  } else if ('said' in answer) {
    const { done, answer: found, problem } = answer.said;
    const talk = talks.get(done);
    talks.delete(done);
    if (problem === undefined) talk?.done(found);
    else talk?.failed(problem);
  } else {
    const found = asked.get(answer.id);
    if (!found) return;
    asked.delete(answer.id);
    answer.files?.forEach(([name, data]) => download(name, data));
    if (answer.problem !== undefined) return found.failed(answer.problem);
    const { name } = found.work;
    const path = ((name === 'create_project' ? found.work.given.new : found.work.given) as { path?: string }).path;
    if (CHANGES.has(name)) unsaved.add(name === 'create_project' ? path! : held);
    // A demo is not kept until something is done with it.
    if (name === 'copy_project') unsaved.clear();
    // The one that was open is gone, but one that the assistant made may still be on its way.
    if (name === 'open_project' || name === 'create_demo') [...unsaved].filter((p) => p !== path).forEach((p) => unsaved.delete(p));
    if (name === 'migration') shown = { name, given: found.work.given };
    found.done(JSON.parse(answer.answer!));
  }
}

function ask<T>(work: Work): Promise<T> {
  return new Promise((done, failed) => {
    const id = ++last;
    if (LONG.has(work.name)) steps = [0, 0];
    asked.set(id, { work: { ...work, long: LONG.has(work.name) || (!!board && SHARED.has(work.name)), changes: CHANGES.has(work.name), id }, done: done as (answer: unknown) => void, failed });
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

export async function engine<T>(name: string, given: Record<string, unknown> = {}): Promise<T> {
  const problem = unusable.get(given.path);
  if (problem) throw problem;
  // Workers cannot be given the reactive lists of the window.
  const work = { name, given: JSON.parse(JSON.stringify(given)) };
  const path = ((name === 'create_project' ? given.new : given) as { path: string }).path;
  if (!['open_project', 'create_project', 'create_demo'].includes(name) || path === held || !navigator.locks) return ask<T>(work);
  // Two tabs would overwrite each other's changes.
  const free = await reserve(path);
  if (!free) throw 'This project is open in another tab. Close it there first.';
  try {
    const answer = await ask<T>(work);
    release();
    [release, held] = [free, path];
    return answer;
  } catch (e) {
    free();
    throw e;
  }
}

/** Keeps other tabs from a project until the answer is called. */
const reserve = (path: string) => new Promise<(() => void) | null>((done, failed) => {
  navigator.locks.request(path, { ifAvailable: true }, (lock) => (lock ? new Promise<void>((free) => done(free)) : done(null))).catch(failed);
});

export type { Kept } from '../web/store';
export const keptProjects = list;
export const removeKept = async (path: string) => {
  const free = path !== held && navigator.locks ? await reserve(path) : () => {};
  if (!free) throw 'This project is open in another tab. Close it there first.';
  await remove(path);
  free();
};
/** Says why the browser could not keep a change. */
export const whenNotKept = (say: typeof notKept) => { notKept = say; };

export const progress = async () => steps;

/** Ends the worker, since it hears nothing while it works, and starts another with the project as it was. */
function stop() {
  const running = asked.values().next().value;
  if (!running || kept?.id !== running.work.id) return;
  asked.delete(running.work.id);
  restart();
  running.done(null);
}

/** A helper stopped for good, for which the engine would wait for ever. */
function broken(why: string) {
  const running = asked.values().next().value;
  const ended = 'The engine stopped, perhaps because this needs more memory than a browser gives. The project is as it was before.';
  const talk = kept && talks.get(kept.id);
  if (kept && running?.work.id === kept.id) {
    asked.delete(kept.id);
    restart();
    running.failed(`${ended} The desktop app can do more. (${why})`);
  } else if (talk) {
    talks.delete(kept!.id);
    restart();
    talk.failed(`${ended} Try something smaller, or the desktop app.`);
  }
}

function restart() {
  stopping = false;
  atWork = false;
  worker!.then((w) => w.terminate());
  const { path, data } = kept!;
  const again: Work[] = path ? [{ name: 'open_project', given: { path } }] : [];
  if (path && shown) again.push(shown);
  kept = undefined;
  talks.forEach((t) => t.failed('The assistant was interrupted. Send your message again.'));
  talks.clear();
  take(start(again, path ? [[path, data]] : []));
}

/** Goes on with another worker, which gets all that was not answered. Later ones find it themselves. */
function take(fresh: Promise<Worker>) {
  worker = fresh;
  const waiting = [...asked.values()];
  fresh.then((w) => waiting.forEach((a) => w.postMessage(a.work)));
}

export async function cancel() {
  const running = asked.values().next().value;
  if (!running || !LONG.has(running.work.name)) return;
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
/** Another number for each folder, also in later visits, since kept projects are known by their path. */
let folders = Date.now();

/** The place in memory, and in what the browser keeps. */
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
  // Reading can be done again, but changes under way would be lost.
  if (unsaved.size || atWork || [...asked.values()].some(({ work }) => LONG.has(work.name) || CHANGES.has(work.name))) event.preventDefault();
});

// The assistant. Its key is only in the memory of this page, unless the person
// wants the browser to keep it.
export class Channel<T> { onmessage: (message: T) => void = () => {}; }

/** What needs answers from the model, by number. */
const talks = new Map<number, { message: { talk: Talk }; done: (answer: unknown) => void; failed: (problem: string) => void }>();
/** The conversation so far, as the engine wants it back. */
let conversation: unknown;
/** Where news of the conversation goes. */
let screen_ = new Channel<ChatNews>();
/** A tool is running, and hears nothing. */
let atWork = false;
/** What the assistant is doing, as it was told last. */
let step: ChatNews | undefined;
/** The answer that is being made. */
let sending: { id: number; ended: Promise<unknown> } | undefined;

interface Chosen { provider: string; address: string; model: string }
const saved: { model: Chosen | null; key?: string } = JSON.parse(localStorage.getItem('assistant') ?? '{"model":null}');
let key = saved.key ?? '';

function talk(what: string, given: Record<string, unknown>) {
  const id = ++last;
  const answer = new Promise<unknown>((done, failed) => {
    const message = { talk: { id, what, with: JSON.parse(JSON.stringify(given)) } };
    talks.set(id, { message, done, failed });
    worker ??= start([], []);
    const mine = worker;
    mine.then((w) => { if (worker === mine) w.postMessage(message); }, (e) => { talks.delete(id); failed(String(e)); });
  });
  return { id, answer };
}

async function send({ events, ...message }: Record<string, unknown>) {
  await sending?.ended;
  if (!saved.model || !key) throw 'Choose a model and type your key first.';
  screen_ = events as Channel<ChatNews>;
  // A folder of its own, since kept projects are known by their path.
  const { id, answer } = talk('chat_send', { ...message, model: saved.model, key, folder: `/projects/${++folders}`, state: conversation });
  sending = { id, ended: answer.catch(() => {}).then(() => { sending = undefined; }) };
  await answer;
}

async function stopTalking() {
  const mine = sending;
  if (!mine) return;
  ask({ name: 'chat_stop', given: {} }).catch(() => {});
  await Promise.race([mine.ended, new Promise((done) => setTimeout(done, 1000))]);
  if (sending !== mine) return;
  // A long tool hears nothing, so it is ended, and the project is as it was before.
  if (atWork && kept?.id === mine.id) {
    const waiting = talks.get(mine.id);
    talks.delete(mine.id);
    restart();
    waiting?.done(null);
  }
  await mine.ended;
}

const settings = () => ({ model: saved.model, local: false, folder: null, needs_key: !key, keeps_key: !!saved.key });

const commands: Record<string, (given: Record<string, unknown>) => unknown> = {
  assistant_settings: settings,
  assistant_has_key: () => !!key,
  assistant_models: (given) => talk('assistant_models', { ...given, key: given.key ?? key }).answer,
  test_assistant: (given) => talk('test_assistant', { ...given, key: given.key ?? key }).answer,
  save_assistant: ({ model, key: typed, keep }) => {
    if (typed !== null) key = typed as string;
    saved.model = model as Chosen;
    saved.key = keep && key ? key : undefined;
    localStorage.setItem('assistant', JSON.stringify(saved));
    return settings();
  },
  assistant_jobs: () => ask({ name: 'assistant_jobs', given: {} }),
  census_categories: (given) => ask({ name: 'census_categories', given }),
  chat_send: send,
  chat_decide: (given) => ask({ name: 'chat_decide', given }),
  chat_stop: stopTalking,
  chat_new: async () => {
    await stopTalking();
    conversation = undefined;
  },
  open_source: ({ address }) => {
    const known = ['https://www.nomisweb.co.uk/', 'https://www.ons.gov.uk/', 'https://services1.arcgis.com/'];
    if (known.some((k) => (address as string).startsWith(k))) window.open(address as string, '_blank', 'noopener');
  },
};

export const invoke = async <T>(name: string, given: Record<string, unknown> = {}): Promise<T> => await commands[name](given) as T;
