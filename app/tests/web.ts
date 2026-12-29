// Gives the same commands to the engine of the desktop and to the one of the
// web version, and compares every answer and every exported file.
//   npm run test:web            (after npm run engine; both without and with threads)
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { Worker as Thread } from 'node:worker_threads';
import { Board, Crew } from '../src/web/crew';
import { Engine } from '../src/web/engine';
import { Files } from '../src/web/files';

const root = resolve(process.cwd(), '..');
const folder = mkdtempSync(join(tmpdir(), 'zds-web-'));
const files = new Files();
for (const demo of readdirSync(`${root}/demo`)) for (const name of readdirSync(`${root}/demo/${demo}`)) files.write(`/demo/${demo}/${name}`, new Uint8Array(readFileSync(`${root}/demo/${demo}/${name}`)));

type Step = [name: string, given: object];
const contiguity = { rule: 'rook', tolerance: null, link_islands: true };
const base = { zones: 12, compactness: 0, runs: 6, seed: 7, max_sweeps: 100, contiguity, graphics_card: null, annealing: false, exact_groups: false, fewest: 1, balance: true };
const equal = { aim: 'equal-totals', field: 'POP2001', squared: true, weight: 1 };
const alike = { aim: 'similar-values', field: 'POP2010', per: null, log: true, weight: 1 };
const stay = { aim: 'moves-inside', flows: '2001', beyond_chance: true, weight: 1 };
const out = (name: string) => `@/out/${name}`;
const steps: Step[] = [
  ['open_project', { path: '@/projects/none.gpkg' }],
  ['peek_map', { path: '#/UK_Districts/UK_Districts.shp', encoding: null }],
  ['peek_table', { path: '#/UK_Districts/Flows.csv', sheet: null }],
  ['sheets', { path: '#/UK_Districts/Flows.csv' }],
  ['create_demo', { path: '@/projects/uk.gpkg', demo: 'migration' }],
  ['create_demo', { path: '@/projects/uk.gpkg', demo: 'migration' }],
  ['map', {}],
  ['pieces', { contiguity }],
  ['links', { contiguity }],
  ['edit_link', { contiguity, areas: [0, 9], link: true }],
  ['export_links', { contiguity, path: out('links.csv') }],
  ['import_links', { contiguity, path: out('links.csv') }],
  ['set_link_edits', { edits: { linked: [], unlinked: [] } }],
  ['advice', { criteria: [equal, alike] }],
  ['run', { name: 'equal', spec: { ...base, criteria: [equal] } }],
  ['run', { name: 'several', spec: { ...base, criteria: [equal, alike, stay], fewest: 4, compactness: 0.2 } }],
  ['run', { name: 'thorough', spec: { ...base, criteria: [alike], annealing: true, exact_groups: true, runs: 3 } }],
  ...[1, 2, 3].flatMap((run): Step[] => [['solutions', { run }], ['zoning', { run, rank: 1 }], ['zoning', { run, rank: 3 }]]),
  ...['zones', 'areas'].flatMap((content) => ['gpkg', 'shp', 'parquet', 'csv'].map((kind): Step => ['export', { run: 2, rank: 1, content, path: out(`${content}.${kind}`) }])),
  ['explore', { name: 'numbers', spec: { ...base, criteria: [alike], runs: 2 }, range: { lowest: 4, highest: 20, measure: 'bic', shuffles: 2 } }],
  ['borders', { run: 3, study: null, percent: 5, effort: 1 }],
  ['save_borders', { path: out('borders.csv') }],
  ['revealing_totals', { run: 1, rank: 1, least: 100000 }],
  ['copy_project', { full: out('full.gpkg'), lite: out('lite.gpkg'), options: { every_zoning: false, totals: [1, 1] } }],
  ['count', { spec: { ...base, criteria: [equal], zones: 2 }, most: 3 }],
  ['field_uses', {}],
  ['migration', { wanted: { flows: '2005', population: 'POP2005', least: 1, places: { kind: 'run', run: 1, rank: 1 } } }],
  ['largest_flows', { most: 20, place: null }],
  ['distance_model', { spec: { decay: 'power', inside: false, likely: false } }],
  ['save_distance_model', { pairs: false, path: out('model.csv') }],
  ['save_migration', { content: { content: 'places', long: false }, path: out('places.csv') }],
  ['compare_scales', { spec: { flows: '2001', population: 'POP2001', least: 1, model: null, compared: { kind: 'random', contiguity, from: 10, to: 40, step: 10, each: 5, seed: 1 } } }],
  ['export_scale', { id: 1, every: true, path: out('scales.csv') }],
  // Large removals, for which SQLite needs temporary files.
  ['remove_scale', { id: 1 }],
  ['set_flow_population', { name: '2010', population: null }],
  ['remove_flows', { name: '2010' }],
  ['remove_fields', { names: ['NAME'] }],
  ['remove_fields', { names: ['POP2001'] }],
  ['map', {}],
  ['no_such_command', {}],
  ['open_project', { path: '@/projects/uk.gpkg' }],
];

const place = (step: Step, disk: string, demos: string): Step => [step[0], JSON.parse(JSON.stringify(step[1]).replaceAll('"@', `"${disk}`).replaceAll('"#', `"${demos}`))];
for (const name of ['projects', 'out']) mkdirSync(join(folder, name));
const disk = folder.replaceAll('\\', '/');
const input = steps.map((step) => place(step, disk, `${root}/demo`.replaceAll('\\', '/'))).map(([name, given]) => `${name}\t${JSON.stringify(given)}\n`).join('');
let begun = performance.now();
const native = execFileSync('cargo', ['run', '-q', '--release', '-p', 'zds-commands', '--example', 'answer', '--', `${root}/demo`], { cwd: root, input, maxBuffer: 1e9 }).toString().split('\n');
console.log(`desktop: ${Math.round(performance.now() - begun)} ms, with starting`);

// Node has other workers than browsers.
(globalThis as { Worker: unknown }).Worker = class {
  onmessage?: (e: { data: unknown }) => void;
  onerror?: (e: Error) => void;
  private thread = new Thread(`const { parentPort } = require('node:worker_threads'); globalThis.onmessage = null; globalThis.postMessage = (m) => parentPort.postMessage(m);
    import(${JSON.stringify(new URL('helper.mjs', import.meta.url).href)}).then(() => parentPort.on('message', (data) => globalThis.onmessage({ data })));`, { eval: true });
  constructor() {
    this.thread.on('message', (data) => this.onmessage?.({ data })).on('error', (e) => this.onerror?.(e));
  }
  postMessage(m: unknown) { this.thread.postMessage(m); }
  terminate() { void this.thread.terminate(); }
};
const cores = Number(process.argv[3] ?? 0);
const crew = cores ? await Crew.gather(cores, new Board()) : undefined;
const engine = new Engine(new WebAssembly.Module(readFileSync(process.argv[2])), files, () => {}, undefined, crew);
let wrong = 0;
/** Without what differs between any two runs: times, durations and folders. */
const same = (key: string, value: unknown) => (['created_at', 'seconds', 'path', 'most_zones'].includes(key) ? undefined : value);
// Sines and cosines may differ in their last digit.
const round = (text: string) => text.replace(/-?\d+\.\d{9,}/g, (n) => Number(n).toPrecision(12));
const plain = (text: string) => (text.startsWith('!') ? text : round(JSON.stringify(JSON.parse(text), same)));
begun = performance.now();
steps.forEach((step, i) => {
  const [name, given] = place(step, '', '/demo');
  const at = performance.now();
  let answer: string;
  try { answer = engine.call(name, given); } catch (e) { answer = `!${e}`; }
  const [a, b] = [plain(native[i]), plain(answer).replaceAll('"/', '"@/')].map((t) => t.replaceAll(JSON.stringify(disk).slice(1, -1), '').replaceAll('@/', '/'));
  const ok = a === b;
  if (!ok) {
    wrong++;
    const from = Math.max(0, [...a].findIndex((c, k) => c !== b[k]) - 60);
    console.log(`DIFFERENT ${name}\n  desktop ${a.slice(from, from + 200)}\n  web     ${b.slice(from, from + 200)}`);
  } else console.log(`same ${name} ${Math.round(performance.now() - at)} ms${a.startsWith('!') ? ` (${a})` : ''}`);
});
console.log(`web${cores ? ` with ${cores} threads` : ''}: ${Math.round(performance.now() - begun)} ms`);

// SQLite writes times and free space, so databases are compared by size only.
const made = new Map(files.take('/out'));
const expected = readdirSync(join(folder, 'out'));
if (expected.sort().join() !== [...made.keys()].sort().join()) { wrong++; console.log('DIFFERENT files', expected, [...made.keys()]); }
for (const name of expected) {
  const [a, b] = [readFileSync(join(folder, 'out', name)), made.get(name) ?? new Uint8Array()];
  const text = (d: Uint8Array) => round(Buffer.from(d).toString());
  const ok = name.endsWith('.gpkg') ? a.length === b.length : name.endsWith('.csv') ? text(a) === text(b) : a.equals(b);
  if (!ok) { wrong++; console.log(`DIFFERENT ${name} ${a.length} ${b.length}`); }
}
console.log(`${expected.length} files compared`);
rmSync(folder, { recursive: true });
console.log(wrong ? `${wrong} differences` : 'No differences.');
process.exit(wrong ? 1 : 0);
