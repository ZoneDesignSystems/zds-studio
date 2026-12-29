// Typed access to the engine's commands (crates/zds-commands), and to those of
// the assistant (src-tauri/src/assistant.rs).
import { Channel, engine, invoke } from '$platform';
import type { FeatureCollection } from 'geojson';

export type Aim =
  | { aim: 'equal-totals'; field: string; squared: boolean }
  | { aim: 'similar-values'; field: string; per: string | null; log: boolean }
  | { aim: 'similar-rates'; cases: string; population: string; chi_square: boolean }
  /** People who move stay in the zone. */
  | { aim: 'moves-inside'; flows: string; beyond_chance: boolean };

export type Criterion = Aim & { weight: number };

/** Positions in the list of criteria. */
export interface Advice {
  overlaps: [number, number, number][];
  skewed: number[];
}

export interface Contiguity {
  rule: 'rook' | 'queen';
  tolerance: number | null;
  link_islands: boolean;
  /** Absent when nothing was edited. */
  edits?: LinkEdits;
}

/** Changes by hand to which areas are neighbours, as pairs of area ids. */
export interface LinkEdits {
  linked: [string, string][];
  unlinked: [string, string][];
}

/** Two areas by position, and 0 for a shared border, 1 for an island linked automatically, 2 for a link by hand. */
export type Link = [number, number, 0 | 1 | 2];

export interface Spec {
  criteria: Criterion[];
  zones: number;
  compactness: number;
  runs: number;
  seed: number;
  max_sweeps: number;
  contiguity: Contiguity;
  /** Absent when the CPU does the search. */
  graphics_card?: string | null;
  annealing: boolean;
  /** Solve small groups of neighbouring zones exactly. */
  exact_groups: boolean;
  /** Fewest areas in a zone. */
  fewest: number;
  /** Weigh goals by how much each can gain. Off in runs of older versions. */
  balance: boolean;
}

export interface Field {
  name: string;
  not_numeric: number;
  total: number;
  unique: boolean;
}

export interface Run {
  id: number;
  scenario: string;
  created_at: string;
  spec: Spec;
  solutions: number;
  best_score: number;
  best_border: number;
  worst_score: number;
  unconverged: number;
  /** Different zonings among the results, and starts that led to the best. Absent for older runs. */
  variety: { different: number; best: number } | null;
  seconds: number;
}

export interface Range {
  lowest: number;
  highest: number;
  measure: 'bic' | 'aic';
  shuffles: number;
}

export interface Point {
  zones: number;
  score: number;
  relative: number[];
  border_length: number;
  evidence: { bic: number; aic: number } | null;
}

/** Scores for a range of zone numbers. */
export interface Exploration {
  id: number;
  scenario: string;
  spec: Spec;
  range: Range;
  curve: { points: Point[]; lucky: number | null };
  /** The best number, those about as good, and the smoothed curve at each point. */
  suggested: { zones: number; from: number; to: number; smooth: number[] } | null;
}

export interface Variable {
  field: string;
  per: string | null;
}

/** What to work out for every possible zoning besides its score. */
export interface Question {
  x: Variable | null;
  y: Variable | null;
  size: string | null;
}

export interface Spread {
  statistic: string;
  defined: number;
  least: number;
  most: number;
  mean: number;
  deviation: number;
  /** 5, 25, 50, 75 and 95%. */
  percentiles: number[];
  bins: number[];
  /** The same statistic for the areas themselves. */
  areas: number | null;
}

/** A study of all zonings that a small map can have. */
export interface Study {
  id: number;
  /** The first of the studies made together, for several numbers of zones. */
  series: number | null;
  scenario: string;
  created_at: string;
  spec: Spec;
  question: Question;
  findings: {
    count: string | null;
    studied: number;
    complete: boolean;
    proven: boolean;
    best: number;
    search: number;
    better_than_search: number;
    spreads: Spread[];
  };
  best: Record<string, number>;
  /** Whether other zonings than the best are there. */
  others: boolean;
  seconds: number;
}

export interface View {
  path: string;
  areas: number;
  crs: string | null;
  fields: Field[];
  sources: { kind: 'map' | 'csv'; path: string; fields: string[]; key: string | null; state: 'unchanged' | 'changed' | 'missing' }[];
  map_encoding: string | null;
  scenarios: { name: string; spec: Spec }[];
  runs: Run[];
  explorations: Exploration[];
  studies: Study[];
  /** Whether the map is small enough to study all its zonings. */
  can_study: boolean;
  /** The most zones that designs may have, in the web version. */
  most_zones: number | null;
  /** Set for a lite copy, which came without source data. */
  lite: 'best-zonings' | 'every-zoning' | null;
  /** Links edited by hand, for new designs. */
  link_edits: LinkEdits;
  /** Migration flows. */
  flows: FlowSet[];
  /** Comparisons of indicators over numbers of zones. */
  scales: Scales[];
  /** What 1,000 zonings of a comparison add to the project file. */
  scale_bytes: number;
  /** Roughly how much each start of a run adds to the project file. */
  start_bytes: number;
  /** The most that a study can add for one number of zones. */
  study_bytes: number;
}

export interface Peek {
  rows: number;
  crs: string | null;
  fields: Field[];
}

/** How often good zonings put a border between neighbouring areas. */
export interface Borders {
  percent: number;
  /** Number of good zonings if all were counted, and otherwise null. */
  zonings: number | null;
  /** Typical error of estimated shares, from 0 to 1. */
  doubt: number | null;
  starts: number | null;
  borders: { areas: [number, number]; share: number }[];
  lines: FeatureCollection;
}

export interface MapData {
  located: boolean;
  bounds: [number, number, number, number];
  ids: string[];
  /** Longitude and latitude of a point inside each area. */
  centres: [number, number][];
  geojson: FeatureCollection;
}

export interface Solution {
  rank: number;
  score: number;
  border_length: number;
  converged: boolean;
  /** Rank of an earlier result with the very same zones. */
  same_as: number | null;
}

export interface Zoning {
  zone_of: number[];
  colours: number[];
  headings: string[];
  rows: number[][];
  criteria: { label: string; weight: number; relative: number | null; reached: number | null; detail: string }[];
}

export interface NewProject {
  path: string;
  map: string;
  id_field: string | null;
  encoding: string | null;
  crs: string | null;
  fields: string[];
}

export { cancel, openManual, progress } from '$platform';
export const peekMap = (path: string, encoding: string | null) => engine<Peek>('peek_map', { path, encoding });
/** A sheet of an Excel workbook. */
export interface Sheet { name: string; rows: number; columns: number }
/** Sheets that hold something; none for other files. */
export const sheets = (path: string) => engine<Sheet[]>('sheets', { path });
export const peekTable = (path: string, sheet: string | null) => engine<Peek>('peek_table', { path, sheet });
export const createProject = (details: NewProject) => engine<View>('create_project', { new: details });
export const createDemo = (path: string, demo: 'zones' | 'migration') => engine<View>('create_demo', { path, demo });
export const openProject = (path: string) => engine<View>('open_project', { path });
export const addFields = (path: string, sheet: string | null, key: string | null, encoding: string | null, fields: string[]) =>
  engine<{ view: View; summary: { unmatched_units: number; unmatched_rows: number } }>('add_fields', { path, sheet, key, encoding, fields });
export const loadMap = () => engine<MapData>('map');
export const pieces = (contiguity: Contiguity) => engine<{ pieces: number; isolated: number; links: number }>('pieces', { contiguity });
export const links = (contiguity: Contiguity) => engine<Link[]>('links', { contiguity });
export const editLink = (contiguity: Contiguity, areas: [number, number], link: boolean) => engine<LinkEdits>('edit_link', { contiguity, areas, link });
export const exportLinks = (contiguity: Contiguity, path: string) => engine<void>('export_links', { contiguity, path });
export const importLinks = (contiguity: Contiguity, path: string) => engine<LinkEdits>('import_links', { contiguity, path });
export const setLinkEdits = (edits: LinkEdits) => engine<void>('set_link_edits', { edits });
export const advice = (criteria: Criterion[]) => engine<Advice>('advice', { criteria });
export const graphicsCard = () => engine<string | null>('graphics_card');
export const run = (name: string, spec: Spec) => engine<{ run: number; view: View } | null>('run', { name, spec });
export const explore = (name: string, spec: Spec, range: Range) => engine<View | null>('explore', { name, spec, range });
export const count = (spec: Spec, most: number | null) => engine<{ zonings: string | null; bytes: number }[] | null>('count', { spec, most });
export const study = (name: string, spec: Spec, most: number | null, question: Question) => engine<{ study: number; view: View } | null>('study', { name, spec, most, question });
export const studyZoning = (study: number, kept: string) => engine<Zoning>('study_zoning', { study, kept });
export const borders = (wanted: { run?: number; study?: number; percent: number; effort: number }) => engine<Borders | null>('borders', wanted);
export const saveBorders = (path: string) => engine<void>('save_borders', { path });
/** What a lite copy has besides the map, settings and results. */
export interface Lite {
  every_zoning: boolean;
  /** Run and rank of the zoning whose zones get their totals. */
  totals: [number, number] | null;
}
/** What totals of a result's zones could give away: small numbers, and zones of a single area. */
export interface Revealing {
  small: { field: string; zones: number }[];
  single: number;
}
export const revealingTotals = (run: number, rank: number, least: number) => engine<Revealing>('revealing_totals', { run, rank, least });
export const copyProject = (full: string | null, lite: string | null, options: Lite) => engine<void>('copy_project', { full, lite, options });
/** Whether the project has all fields that a design used. A lite copy may not. */
export const hasFields = (view: View, spec: Spec) => {
  const there = new Set(view.fields.map((f) => f.name.toLowerCase()));
  return spec.criteria.every((c) => (c.aim === 'moves-inside' ? [] : c.aim === 'similar-rates' ? [c.cases, c.population] : [c.field, ...('per' in c && c.per ? [c.per] : [])]).every((f) => there.has(f.toLowerCase())));
};
export const exportStudy = (study: number, path: string) => engine<void>('export_study', { study, path });
export const solutions = (run: number) => engine<Solution[]>('solutions', { run });
export const zoning = (run: number, rank: number) => engine<Zoning>('zoning', { run, rank });
export const exportZoning = (run: number, rank: number, content: 'areas' | 'zones', path: string) =>
  engine<void>('export', { run, rank, content, path });

/** How to read a file of flows. Columns are found by their contents if null. */
export interface FlowOptions {
  /** Sheet of an Excel workbook, if it has several. */
  sheet?: string | null;
  origin: string | null;
  destination: string | null;
  movers: string | null;
  /** Field of the map with the file's codes, or null for the area ids. */
  code_field: string | null;
  swap: boolean;
  leave_out: boolean;
  add_repeats: boolean;
  zero_negatives: boolean;
  /** Field with the people that rates are for. */
  population: string | null;
}
export interface FlowReport {
  /** Origin, destination and movers; null for a square table. */
  columns: [string, string, string] | null;
  /** What a square table says in its corner. */
  corner?: string;
  total: number;
  between: number;
  inside: number;
  inside_areas: number;
  arriving: number;
  leaving: number;
  outside: { code: string; label: string | null; is_origin: boolean; movers: number }[];
  both_ways: number;
  one_way: number;
  unused_areas: number;
  largest: [string, string, number][];
  repeats: number;
  negatives: number;
  lowest: number;
  blanks: number;
  thousands: number;
}
export interface FlowSet { id: number; name: string; path: string; options: FlowOptions; report: FlowReport }
export interface FlowPeek { columns: string[]; code_field: string | null; report: FlowReport | null; error: string | null; problems: string[] }
export type Places = { kind: 'areas' } | { kind: 'run'; run: number; rank: number } | { kind: 'study'; study: number; kept: string };
export interface Indicator { key: string; name: string; unit: string }
/** Indicators of areas or zones, which are both called places. */
export interface Migration {
  wanted: { flows: string; population: string | null; least: number; places: Places };
  names: string[];
  zone_of: number[];
  /** For each place, the area closest to its middle. */
  middle: number[];
  system: (Indicator & { value: number | null })[];
  local: (Indicator & { values: (number | null)[] })[];
  inside_areas: number;
}
/** Origin, destination, movers, and movers the other way. */
export type Flow = [number, number, number, number];
export interface ModelSpec {
  decay: 'power' | 'exponential';
  inside: boolean;
  /** The most likely beta, not the one that gives the mean distance. Absent in older comparisons. */
  likely?: boolean;
}
/** How movement falls with distance. */
export interface DistanceModel {
  spec: ModelSpec;
  beta: number;
  movers: number;
  observed_distance: number;
  predicted_distance: number;
  r_squared: number;
  dissimilarity: number;
  distance_unit: string;
  /** Origin, destination, movers, and movers in the model. */
  more: Flow[];
  fewer: Flow[];
}
export const distanceModel = (spec: ModelSpec) => engine<DistanceModel | null>('distance_model', { spec });
export const saveDistanceModel = (pairs: boolean, path: string) => engine<void>('save_distance_model', { pairs, path });
export type Compared =
  | { kind: 'random'; contiguity: Contiguity; from: number; to: number; step: number; each: number; seed: number }
  | { kind: 'runs'; runs: number[] };
export interface ScaleSpec { flows: string; population: string | null; least: number; model: ModelSpec | null; compared: Compared }
export interface ScaleSpread {
  zones: number;
  zonings: number;
  /** Zonings that have a value. */
  defined: number;
  least: number | null;
  most: number | null;
  mean: number | null;
  deviation: number | null;
  /** 5%, 25%, 50%, 75% and 95%. */
  percentiles: (number | null)[];
}
export interface ScaleIndicator {
  key: string;
  name: string;
  unit: string;
  /** Value of the areas themselves. */
  areas: number | null;
  spreads: ScaleSpread[];
  /** Line through the means against log10 of the number of zones. */
  trend: { start: number; slope: number; r_squared: number; from: number } | null;
}
export interface Scales {
  id: number;
  created_at: string;
  seconds: number;
  spec: ScaleSpec;
  /** Whether every possible zoning was as likely as any other. */
  fair: boolean;
  /** Whether the value of each zoning is kept. */
  every_value: boolean;
  indicators: ScaleIndicator[];
}
export const compareScales = (spec: ScaleSpec) => engine<View | null>('compare_scales', { spec });
export const removeScale = (id: number) => engine<View>('remove_scale', { id });
export const exportScale = (id: number, every: boolean, path: string) => engine<void>('export_scale', { id, every, path });
export const lookAtFlows = (path: string, options: FlowOptions) => engine<FlowPeek>('look_at_flows', { path, options });
export const addFlows = (name: string, path: string, options: FlowOptions, replace: boolean) => engine<View>('add_flows', { name, path, options, replace });
/** What each field is needed for, for those that something needs. */
export const fieldUses = () => engine<[string, string][]>('field_uses');
export const removeFields = (names: string[]) => engine<View>('remove_fields', { names });
export const removeFlows = (name: string) => engine<View>('remove_flows', { name });
export const setFlowPopulation = (name: string, population: string | null) => engine<View>('set_flow_population', { name, population });
export const migration = (wanted: Migration['wanted']) => engine<Migration>('migration', { wanted });
export const largestFlows = (most: number, place: number | null) => engine<Flow[]>('largest_flows', { most, place });
export const saveMigration = (
  content: { content: 'system' } | { content: 'places'; long: boolean } | { content: 'flows'; most: number | null; place: number | null }, path: string,
) => engine<void>('save_migration', { content, path });

export const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

const plain = new Intl.NumberFormat('en-GB', { maximumFractionDigits: 0 });
const small = new Intl.NumberFormat('en-GB', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const digits = new Intl.NumberFormat('en-GB', { maximumSignificantDigits: 4 });
/** Whole numbers when large, two decimals when small, more only when needed. */
export const show = (v: number) =>
  (Math.abs(v) >= 1000 || Number.isInteger(v) ? plain : Math.abs(v) < 0.1 ? digits : small).format(v);
/** Rough sizes, such as "about 3 MB". */
export const showBytes = (v: number) => {
  const [size, unit] = v >= 1e9 ? [v / 1e9, 'GB'] : v >= 1e6 ? [v / 1e6, 'MB'] : [v / 1e3, 'kB'];
  return `about ${size.toLocaleString('en-GB', { maximumSignificantDigits: 2 })} ${unit}`;
};
/** Counts that may be too long to read in full. */
export const showCount = (v: string) => {
  if (v.length <= 12) return plain.format(BigInt(v));
  return `about ${Number(`${v[0]}.${v.slice(1, 3)}`).toFixed(1)} × 10${[...String(v.length - 1)].map((d) => '⁰¹²³⁴⁵⁶⁷⁸⁹'[Number(d)]).join('')}`;
};
/** Scores, with enough digits to tell close ones apart. */
export const showScore = (v: number) => (Math.abs(v) >= 1000 ? plain : digits).format(v);

export type Provider = 'lm-studio' | 'ollama' | 'anthropic' | 'open-ai' | 'google' | 'open-router' | 'other';

/** A model for the assistant. Its key stays with the engine. */
export interface AssistantModel {
  provider: Provider;
  /** Empty for the usual one. */
  address: string;
  model: string;
}

export interface AssistantSettings {
  model: AssistantModel | null;
  local: boolean;
  folder: string | null;
  /** Only in a browser, which forgets the key unless it should keep it. */
  needs_key?: boolean;
  keeps_key?: boolean;
}

/** Files that the assistant would like to download. */
export interface Offer {
  number: number;
  project: string;
  /** The project is there already, and gets more fields. */
  adds: boolean;
  items: { kind: 'boundaries' | 'variable' | 'moves'; title: string; detail: string; source: string; licence: string; address: string; copied: string | null; needed: boolean }[];
}

/** A table of the census, with one topic. */
export interface CensusTable { dataset: string; name: string; code: string; counts: string }
export interface Categories { dimension: string; about: string; names: string[] }

export type ChatEvent =
  | { kind: 'tables'; tables: CensusTable[] }
  | { kind: 'text'; text: string }
  | { kind: 'step'; id: string; tool: string; title: string; percent: number | null; state: 'running' | 'done' | 'failed'; problem: string | null }
  | { kind: 'question'; question: string; choices: string[] }
  | ({ kind: 'migration' } & Sight)
  | { kind: 'project'; path: string }
  | { kind: 'offer'; offer: Offer };

export const assistantSettings = () => invoke<AssistantSettings>('assistant_settings');
export const assistantHasKey = (model: AssistantModel) => invoke<boolean>('assistant_has_key', { model });
export const assistantModels = (model: AssistantModel, key: string | null) => invoke<string[]>('assistant_models', { model, key });
export const testAssistant = (model: AssistantModel, key: string | null) => invoke<void>('test_assistant', { model, key });
/** `keep` is for a browser: whether it keeps the key. */
export const saveAssistant = (model: AssistantModel, key: string | null, keep = false) => invoke<AssistantSettings>('save_assistant', { model, key, keep });
/** What the Design panel holds, for the assistant. */
export interface Panel {
  name: string;
  /** Without unfinished goals, and with 0 zones if there is no number. */
  spec: Spec;
  find_between: [number, number] | null;
}

/** What the window shows, for the assistant. */
export interface Shown {
  context: string;
  project: string | null;
  panel: Panel | null;
  /** The design on the map, such as "run 3". */
  design: [string, Spec] | null;
  /** What the Migration panel is set to. */
  moves: { flows: string; least: number } | null;
}

/** Migration that the assistant measured. */
export interface Sight { project: string; flows: string; places: Places; indicator: string | null }

/** Census categories that were ticked: the dimension and the name of each. */
export interface Picked { dataset: string; categories: [string, string][] }
/** A job that the assistant has a guide for. */
export interface Job { name: string; title: string; about: string }
export const assistantJobs = () => invoke<Job[]>('assistant_jobs');
export function chatSend(text: string, picked: Picked[] | undefined, job: string, shown: Shown, onevent: (event: ChatEvent) => void) {
  const events = new Channel<ChatEvent>();
  events.onmessage = onevent;
  return invoke<void>('chat_send', { text, picked: picked ?? null, job: job || null, shown, events });
}
export const chatDecide = (number: number, accepted: number[]) => invoke<boolean>('chat_decide', { number, accepted });
export const chatStop = () => invoke<void>('chat_stop');
export const chatNew = () => invoke<void>('chat_new');
export const censusCategories = (dataset: string) => invoke<Categories[]>('census_categories', { dataset });
export const openSource = (address: string) => invoke<void>('open_source', { address });

/** The number of zones to start from: the suggested one or, for moves beyond chance alone, the lowest point. Other goals have none. */
export function startingNumber({ suggested, spec, curve }: Exploration): number | null {
  if (suggested) return suggested.zones;
  const [goal, ...others] = spec.criteria;
  if (others.length || goal.aim !== 'moves-inside' || !goal.beyond_chance || !curve.points.length) return null;
  return curve.points.reduce((a, b) => (b.score < a.score ? b : a)).zones;
}
