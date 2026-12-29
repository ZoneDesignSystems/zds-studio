// Runs the engine beside the page, one command after another.
import { unzipSync, zipSync } from 'fflate';
import { Engine, Stopped } from './engine';
import { Files } from './files';
import { read, write } from './store';

export interface Work {
  name: string;
  given: Record<string, unknown>;
  /** The page may stop it, so it first gets a copy of the project to go back to. */
  long?: boolean;
  /** The project is different afterwards, so the browser keeps it again. */
  changes?: boolean;
  /** Instead of a command: files that the person chose, and the kinds wanted. */
  chosen?: { folder: string; files: [string, Uint8Array][]; wanted: string[] };
}
export type Answer =
  | { steps: [number, number] }
  | { kept: { id: number; path: string; data: Uint8Array } }
  /** The browser has the project as it is now, or this was the problem. */
  | { stored: string }
  | { id: number; answer?: string; problem?: string; files?: [string, Uint8Array][] };
interface Begin { module: WebAssembly.Module; demos: string; files: [string, Uint8Array][]; first: Work[] }

const DEMOS: Record<string, [folder: string, files: string[]]> = {
  zones: ['England_LSOA21', ['shp', 'shx', 'dbf', 'prj', 'cpg'].map((e) => `England_LSOA21.${e}`)],
  migration: ['UK_Districts', [...['shp', 'shx', 'dbf', 'prj', 'cpg'].map((e) => `UK_Districts.${e}`), 'Flows.csv']],
};

const files = new Files();
let begin: Begin;
let engine: Engine;
let project = '';
let told = 0;
/** The indicators shown last, which a new engine has to know again before they can be saved. */
let seen: Work | undefined;

const tell = (answer: Answer, moved: Uint8Array[] = []) => (postMessage as (m: Answer, t: Transferable[]) => void)(answer, moved.map((d) => d.buffer as ArrayBuffer));

function fresh() {
  engine = new Engine(begin.module, files, (finished, planned) => {
    const now = performance.now();
    if (now - told > 100 || finished >= planned) {
      told = now;
      tell({ steps: [finished, planned] });
    }
  });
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

function command({ name, given }: Work) {
  try {
    const answer = engine.call(name, given);
    if (name === 'migration') seen = { name, given };
    if (['open_project', 'create_project', 'create_demo'].includes(name)) {
      project = ((name === 'create_project' ? given.new : given) as { path: string }).path;
      files.keepOnly('/projects', project);
      files.clear('/in');
      files.clear('/demo');
      seen = undefined;
    }
    return answer;
  } catch (e) {
    if (!(e instanceof Stopped)) throw e;
    // The files are still there, and SQLite undoes what was half written.
    fresh();
    if (project && name !== 'open_project') engine.call('open_project', { path: project });
    if (seen && name !== 'migration') engine.call(seen.name, seen.given);
    throw `The engine stopped, perhaps because this needs more memory than a browser gives. The project is as it was before. The desktop app can do more. (${e.message})`;
  }
}

/** Set while the project is being stored, and whether it has changed since that began. */
let storing: Promise<void> | undefined;
let again = false;

/** Has the browser keep the project. Changes that come quickly are stored together. */
function store() {
  if (storing) return void (again = true);
  storing = (async () => {
    let problem = '';
    do {
      again = false;
      try {
        const data = files.read(project);
        if (data) await write(project, data);
        problem = '';
      } catch (e) {
        problem = String(e);
      }
    } while (again);
    storing = undefined;
    tell({ stored: problem });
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
    if (long) {
      const data = files.read(project)?.slice() ?? new Uint8Array();
      tell({ kept: { id, path: project, data } }, [data]);
    }
    const answer = command(asked);
    const made = results();
    tell({ id, answer, files: made }, made.map(([, data]) => data));
    if (changes) store();
  } catch (e) {
    files.take('/out');
    tell({ id, problem: String(e) });
  }
}

let queue: Promise<unknown> = Promise.resolve();
onmessage = (event: MessageEvent<Begin | (Work & { id: number })>) => {
  const message = event.data;
  if (!('module' in message)) return void (queue = queue.then(() => work(message)));
  begin = message;
  message.files.forEach(([path, data]) => files.write(path, data));
  fresh();
  message.first.forEach(command);
};
