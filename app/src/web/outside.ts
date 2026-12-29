// What the engine asks of the outside: data services, which it waits for, and
// the service that runs the model, whose answer comes in parts. Nothing else
// is ever reached from here.

const SERVICES = ['https://www.nomisweb.co.uk/', 'https://services1.arcgis.com/'];
const MODELS = 'https://openrouter.ai/api/v1/';

export interface Heard { number: number; status?: number; part?: string; ended?: boolean }
export interface Request { url: string; key: string | null; body: string | null; seconds: number | null }

/** Gets something from a data service, or with `page:` a file that comes with the page (`own`), and waits, which only a worker may do. The status is 0 if nobody answered. */
export function get({ url: wanted, form }: { url: string; form: string | null }, own: string): [status: number, data: Uint8Array] {
  const url = wanted.startsWith('page:') ? own + wanted.slice(5) : wanted;
  if (![...SERVICES, own].some((s) => url.startsWith(s))) return [0, new Uint8Array()];
  for (let again = false; ; again = true) {
    const asked = new XMLHttpRequest();
    asked.open(form === null ? 'GET' : 'POST', url, false);
    asked.responseType = 'arraybuffer';
    asked.timeout = 120_000;
    if (form !== null) asked.setRequestHeader('Content-Type', 'application/x-www-form-urlencoded');
    try {
      asked.send(form);
    } catch { /* The status says it. */ }
    if (again || (asked.status > 0 && asked.status < 500)) return [asked.status, new Uint8Array((asked.response as ArrayBuffer | null) ?? new ArrayBuffer(0))];
  }
}

/** Requests to the model that are going on. */
export class Models {
  private last = 0;
  private open = new Map<number, AbortController>();

  constructor(private hear: (news: Heard) => void) {}

  ask(request: Request): number {
    const number = ++this.last;
    const stop = new AbortController();
    this.open.set(number, stop);
    this.follow(number, request, stop.signal);
    return number;
  }

  forget(number: number) {
    this.open.get(number)?.abort();
    this.open.delete(number);
  }

  forgetAll() {
    [...this.open.keys()].forEach((n) => this.forget(n));
  }

  private async follow(number: number, { url, key, body, seconds }: Request, stop: AbortSignal) {
    // Nobody waits any more after it was forgotten.
    const tell = (news: Omit<Heard, 'number'>) => { if (this.open.has(number)) this.hear({ number, ...news }); };
    try {
      if (!url.startsWith(MODELS)) throw new Error('not the service for models');
      const answer = await fetch(url, {
        method: body === null ? 'GET' : 'POST', body, credentials: 'omit',
        headers: { ...(key && { Authorization: `Bearer ${key}` }), ...(body !== null && { 'Content-Type': 'application/json' }) },
        signal: seconds === null ? stop : AbortSignal.any([stop, AbortSignal.timeout(1000 * seconds)]),
      });
      tell({ status: answer.status });
      // Letters can be split between two parts.
      const letters = new TextDecoder();
      const reader = answer.body?.getReader();
      for (let next = await reader?.read(); next && !next.done; next = await reader?.read()) tell({ part: letters.decode(next.value, { stream: true }) });
      tell({ part: letters.decode(), ended: true });
    } catch {
      tell({ ended: false });
    }
  }
}
