// The conversation with the assistant. It is kept here, outside the window's
// parts, so that it goes on when another project is shown.
import * as api from './api';

export type Entry =
  | { who: 'person' | 'assistant' | 'error'; text: string }
  | { who: 'step'; id: string; title: string; times: number; percent: number | null; state: 'running' | 'done' | 'failed'; problem?: string | null; changed?: boolean; settings?: Made; sight?: api.Sight }
  | { who: 'question'; question: string; choices: string[] }
  | { who: 'tables'; tables: api.CensusTable[] }
  | { who: 'offer'; offer: api.Offer; keep: boolean[]; state: 'open' | 'accepted' | 'declined' | 'over' };

/** Settings that the assistant used, to look at in the Design panel. */
export interface Made { project: string; name: string; spec: api.Spec; run?: number }
export type Step = Extract<Entry, { who: 'step' }>;

export const chat = $state<{ entries: Entry[]; draft: string; job: string; answering: boolean; settings?: api.AssistantSettings }>({ entries: [], draft: '', job: '', answering: false });

/** Called when the assistant made or changed a project. */
let onproject: (path: string, step?: Step) => void = () => {};
export function followProjects(follow: (path: string, step?: Step) => void) {
  onproject = follow;
}

/** Called when the assistant measured migration. */
let onsight: (sight: api.Sight) => void = () => {};
export function followMigration(follow: (sight: api.Sight) => void) {
  onsight = follow;
}

/** Changes with each new chat, so that late news of an old one are left out. */
let current = 0;

function hear(event: api.ChatEvent) {
  const last = chat.entries.at(-1);
  if (event.kind === 'text') {
    if (last?.who === 'assistant') last.text += event.text;
    else if (event.text.trim()) chat.entries.push({ who: 'assistant', text: event.text.trimStart() });
  } else if (event.kind === 'step') {
    const step = chat.entries.findLast((e) => e.who === 'step' && e.id === event.id && e.state === 'running');
    if (step) Object.assign(step, { percent: event.percent, state: event.state, problem: event.problem });
    // The same thing again stays on one line.
    else if (last?.who === 'step' && last.title === event.title && last.state === 'done' && !last.changed && !last.sight) Object.assign(last, { id: event.id, times: last.times + 1, percent: event.percent, state: event.state });
    else chat.entries.push({ who: 'step', id: event.id, title: event.title, times: 1, percent: event.percent, state: event.state });
  } else if (event.kind === 'question') {
    chat.entries.push({ who: 'question', question: event.question, choices: event.choices });
  } else if (event.kind === 'migration') {
    const { kind: _, ...sight } = event;
    const step = chat.entries.findLast((e) => e.who === 'step');
    if (step) step.sight = sight;
    onsight(sight);
  } else if (event.kind === 'tables') {
    chat.entries.push({ who: 'tables', tables: event.tables });
  } else if (event.kind === 'offer') {
    chat.entries.push({ who: 'offer', offer: event.offer, keep: event.offer.items.map(() => true), state: 'open' });
  } else {
    // The step that did it.
    const step = chat.entries.findLast((e) => e.who === 'step');
    if (step) step.changed = true;
    onproject(event.path, step);
  }
}

export async function send(text: string, shown: api.Shown, picked?: api.Picked[]) {
  const mine = current;
  chat.entries.push({ who: 'person', text });
  chat.answering = true;
  try {
    await api.chatSend(text, picked, chat.job, shown, (event) => { if (mine === current) hear(event); });
  } catch (e) {
    if (mine === current) chat.entries.push({ who: 'error', text: String(e) });
  }
  if (mine !== current) return;
  chat.answering = false;
  for (const e of chat.entries) {
    if (e.who === 'offer' && e.state === 'open') e.state = 'over';
    if (e.who === 'step' && e.state === 'running') e.state = 'failed';
  }
}

export async function decide(entry: Extract<Entry, { who: 'offer' }>, accept: boolean) {
  entry.state = accept ? 'accepted' : 'declined';
  if (!(await api.chatDecide(entry.offer.number, accept ? entry.keep.flatMap((k, i) => (k ? [i] : [])) : []))) entry.state = 'over';
}

export async function startAgain() {
  current++;
  chat.entries = [];
  chat.job = '';
  chat.answering = false;
  await api.chatNew();
}
