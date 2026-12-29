// Runs the engine beside the page, one command after another.
import { unzipSync, zipSync } from 'fflate';
import { Board, Crew } from './crew';
import { Engine, Stopped } from './engine';
import { Files } from './files';
import { Models, get, type Heard } from './outside';
import { read, write } from './store';

export interface Work {
  name: string;
  given: Record<string, unknown>;
  /** The page may end this worker meanwhile, so it first gets a copy of the project to go back to. */
  long?: boolean;
  /** The project is different afterwards, so the browser keeps it again. */
  changes?: boolean;
  /** Instead of a command: files that the person chose, and the kinds wanted. */
  chosen?: { folder: string; files: [string, Uint8Array][]; wanted: string[] };
}
/** Something of the assistant that needs answers from the model. */
export interface Talk { id: number; what: string; with: Record<string, unknown> }
export type ChatNews = { kind: string } & Record<string, unknown>;
export type Answer =
  | { steps: [number, number] }
  /** Before something that may be stopped: the project as it is, or nothing if the last copy is still right. */
  | { kept: { id: number; path: string; data?: Uint8Array } }
  /** The browser has the project as it is now, or this was the problem. */
  | { stored: string; path: string }
  /** For the conversation. */
  | { chat: ChatNews }
  /** Files that the assistant saved. */
  | { saved: [string, Uint8Array][] }
  /** There is no engine with helpers here, because of this. */
  | { alone: string }
  | { said: { done: number; answer?: unknown; problem?: string } }
  | { id: number; answer?: string; problem?: string; files?: [string, Uint8Array][] };
/** With a board, `cores` helpers share the work. */
export interface Begin { module: WebAssembly.Module; cores: number; board?: SharedArrayBuffer; demos: string; files: [string, Uint8Array][]; first: Work[] }

const DEMOS: Record<string, [folder: string, files: string[]]> = {
  zones: ['England_LSOA21', ['shp', 'shx', 'dbf', 'prj', 'cpg'].map((e) => `England_LSOA21.${e}`)],
  migration: ['UK_Districts', [...['shp', 'shx', 'dbf', 'prj', 'cpg'].map((e) => `UK_Districts.${e}`), 'Flows.csv']],
};

const files = new Files();
let begin: Begin;
let engine: Engine;
let crew: Crew | undefined;
let project = '';
let told = 0;
/** Whether the page has a copy of the project as it is now. */
let copied = false;
/** What the assistant is doing: its requests, its step, and where it puts new projects. */
const talks = new Set<number>();
let talking = false;
let step: ChatNews | undefined;
let folder = '';
const models = new Models((heard) => then(() => {
  engine.call('heard', heard satisfies Heard);
  return talkOn();
}));
/** The indicators shown last, which a new engine has to know again before they can be saved. */
let seen: Work | undefined;

const tell = (answer: Answer, moved: Uint8Array[] = []) => (postMessage as (m: Answer, t: Transferable[]) => void)(answer, moved.map((d) => d.buffer as ArrayBuffer));

async function fresh() {
  crew?.end();
  crew = begin.board && await Crew.gather(begin.cores, new Board(begin.board));
  engine = new Engine(begin.module, files, (finished, planned) => {
    const now = performance.now();
    if (now - told > 100 || finished >= planned) {
      told = now;
      if (talking && step) tell({ chat: { ...step, percent: planned ? Math.floor((100 * Math.min(finished, planned)) / planned) : null } });
      else tell({ steps: [finished, planned] });
    }
  }, { news, ask: (request) => models.ask(request), forget: (number) => models.forget(number), get: (what) => get(what, new URL('../data/', begin.demos).href) }, crew);
}

/** What the assistant tells. */
function news(what: unknown) {
  const { chat, ...said } = what as { chat?: ChatNews; done: number };
  if (!chat) {
    talks.delete(said.done);
    if (!talks.size) folder = '';
    return tell({ said });
  }
  if (chat.kind === 'step') step = chat.state === 'running' ? chat : undefined;
  if (chat.kind === 'project') {
    if (chat.path === project) copied = false;
    store(chat.path as string);
  }
  tell({ chat });
}

/** Gives the page a copy of the project, to go back to if it ends this worker. */
async function keep(id: number) {
  // What is being stored would be lost.
  await storing;
  const data = copied ? undefined : files.read(project)?.slice() ?? new Uint8Array();
  copied = true;
  tell({ kept: { id, path: project, data } }, data ? [data] : []);
}

/** Lets the assistant go on as far as it can. */
async function talkOn() {
  if (!talks.size) return;
  let paused = false;
  talking = true;
  try {
    paused = engine.call('talk_on', {}) === 'true';
  } catch (e) {
    await recover();
  }
  talking = false;
  const made = results();
  if (made.length) tell({ saved: made }, made.map(([, data]) => data));
  if (!paused) return;
  // A tool comes next, during which nothing is heard. Before that, messages may come in.
  await keep(Math.max(...talks));
  setTimeout(() => then(talkOn), 0);
}

async function talk({ id, what, with: given }: Talk) {
  talks.add(id);
  if (what === 'chat_send') folder = given.folder as string;
  try {
    engine.call('talk', { id, what, with: given });
  } catch (e) {
    if (e instanceof Stopped) return recover();
    talks.delete(id);
    return tell({ said: { done: id, problem: String(e) } });
  }
  return talkOn();
}

/** Starts another engine after a fault. The files are still there, and SQLite undoes what was half written. */
async function recover(but?: string) {
  models.forgetAll();
  await fresh();
  if (project && but !== 'open_project') engine.call('open_project', { path: project });
  if (seen && but !== 'migration') engine.call(seen.name, seen.given);
  talks.forEach((done) => tell({ said: { done, problem: 'The engine stopped, perhaps because this needs more memory than a browser gives. The project is as it was before. Try something smaller, or the desktop app.' } }));
  talks.clear();
  step = undefined;
  folder = '';
}

/** Gets a demo, which is compressed because servers may not do that. */
async function demo(which: string) {
  const [folder, names] = DEMOS[which];
  await Promise.all(names.map(async (name) => {
    if (files.read(`/demo/${folder}/${name}`)) return;
    const answer = await fetch(`${begin.demos}${folder}/${name}.gz`);
    if (!answer.ok) throw `The demo could not be downloaded (${answer.status}).`;
    let data = new Uint8Array(await answer.arrayBuffer());
    // Some servers let the browser unpack it already.
    if (data[0] === 0x1f && data[1] === 0x8b)
      data = new Uint8Array(await new Response(new Blob([data]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());
    files.write(`/demo/${folder}/${name}`, data);
  }));
}

const kind = (name: string) => name.split('.').pop()!.toLowerCase();

/** Puts chosen files in the folder, and says which one was meant. */
function choose({ folder, files: chosen, wanted }: NonNullable<Work['chosen']>) {
  const all = chosen.flatMap(([name, data]) => (kind(name) === 'zip'
    ? Object.entries(unzipSync(data)).map(([inside, data]): [string, Uint8Array] => [inside.split('/').pop()!, data]).filter(([inside]) => inside && !inside.startsWith('.'))
    : [[name, data] as [string, Uint8Array]]));
  const main = wanted.flatMap((e) => all.filter(([name]) => kind(name) === e));
  if (!main.length) throw 'None of these files can be used here. For a shapefile, choose the .shp file together with its other parts, or a .zip with all of them.';
  if (main.length > 1) throw `Choose one at a time: ${main.map(([name]) => name).join(', ')}.`;
  const [name] = main[0];
  const stem = name.replace(/\.[^.]+$/, '');
  if (kind(name) === 'shp' && !all.some(([other]) => other.toLowerCase() === `${stem}.dbf`.toLowerCase()))
    throw `A shapefile has several parts. Choose ${stem}.shp together with ${stem}.dbf, ${stem}.shx and ${stem}.prj, or a .zip with all of them.`;
  // Parts are looked for under the very same name, which Windows is not strict about.
  for (const [other, data] of all) {
    const same = other.toLowerCase().startsWith(`${stem.toLowerCase()}.`) && kind(name) === 'shp';
    files.write(`${folder}/${same ? `${stem}.${kind(other)}` : other}`, data);
  }
  return `${folder}/${kind(name) === 'shp' ? `${stem}.shp` : name}`;
}

/** What a command wrote, as one file. */
function results(): [string, Uint8Array][] {
  const made = files.take('/out');
  if (made.length < 2) return made.map(([name, data]) => [name, data.slice()]);
  const main = made.find(([name]) => kind(name) === 'shp') ?? made[0];
  return [[main[0].replace(/\.[^.]+$/, '.zip'), zipSync(Object.fromEntries(made), { level: 6 })]];
}

async function command({ name, given }: Work) {
  try {
    const answer = engine.call(name, given);
    if (name === 'migration') seen = { name, given };
    if (['open_project', 'create_project', 'create_demo'].includes(name)) {
      project = ((name === 'create_project' ? given.new : given) as { path: string }).path;
      // The assistant may still work with others that it made for the same message.
      files.keepOnly('/projects', project, folder || project);
      copied = false;
      files.clear('/in');
      files.clear('/demo');
      seen = undefined;
    }
    return answer;
  } catch (e) {
    if (!(e instanceof Stopped)) throw e;
    copied = false;
    await recover(name);
    throw `The engine stopped, perhaps because this needs more memory than a browser gives. The project is as it was before. The desktop app can do more. (${e.message})`;
  }
}

/** Set while projects are being stored, and those that changed since that began. */
let storing: Promise<void> | undefined;
const changed = new Set<string>();

/** Has the browser keep a project. Changes that come quickly are stored together. */
function store(path: string) {
  changed.add(path);
  storing ??= (async () => {
    for (const path of changed) {
      // Added again if it changes in the meantime, and then its turn comes once more.
      changed.delete(path);
      let problem = '';
      try {
        const data = files.read(path);
        if (data) await write(path, data);
      } catch (e) {
        problem = String(e);
      }
      if (!changed.has(path)) tell({ stored: problem, path });
    }
    storing = undefined;
  })();
}

async function work(asked: Work & { id: number }) {
  const { id, name, given, long, changes, chosen } = asked;
  try {
    if (chosen) return tell({ id, answer: JSON.stringify(choose(chosen)) });
    if (name === 'create_demo') await demo(given.demo as string);
    for (const at of [given.path, (given.new as { path?: string } | undefined)?.path]) if (typeof at === 'string') files.folderOf(at);
    if (name === 'open_project' && !files.read(given.path as string)) {
      const data = await read(given.path as string);
      if (!data) throw 'The browser no longer has this project.';
      files.write(given.path as string, data);
    }
    // Another project takes the place of this one, or the page may end the worker.
    if (long || ['open_project', 'create_project', 'create_demo'].includes(name)) await storing;
    if (long) await keep(id);
    if (changes) copied = false;
    const answer = await command(asked);
    const made = results();
    tell({ id, answer, files: made }, made.map(([, data]) => data));
    if (changes) store(project);
    // It may have waited for this.
    if (name === 'chat_decide' || name === 'chat_stop') await talkOn();
  } catch (e) {
    files.take('/out');
    tell({ id, problem: String(e) });
  }
}

let queue: Promise<unknown> = Promise.resolve();
/** Does something after all that was asked before. */
const then = (what: () => unknown) => void (queue = queue.then(what).catch((e) => console.error(e)));

onmessage = (event: MessageEvent<Begin | { talk: Talk } | (Work & { id: number })>) => {
  const message = event.data;
  if ('talk' in message) return then(() => talk(message.talk));
  if (!('module' in message)) return then(() => work(message));
  then(async () => {
    begin = message;
    message.files.forEach(([path, data]) => files.write(path, data));
    try {
      await fresh();
    } catch (e) {
      if (!begin.board) throw e;
      tell({ alone: String(e) });
      // The page gives the rest to another worker.
      return new Promise(() => {});
    }
    for (const work of message.first) await command(work);
  });
};
