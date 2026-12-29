<script lang="ts">
  import { untrack } from 'svelte';
  import * as api from './api';
  import type { LinkEditor } from './links';
  import Criteria from './Criteria.svelte';
  import Curve from './Curve.svelte';
  import Links from './Links.svelte';
  import { blank, toCriterion, toDrafts, type Draft } from './criteria';

  let { view, ids, running = $bindable(false), blocked = false, editor = $bindable(), onfinished, onexplored, onstudied }: {
    view: api.View;
    /** Codes of the areas, in map order. */
    ids: string[];
    running?: boolean;
    /** Set while links are edited on the map. */
    editor?: LinkEditor;
    onfinished: (run: number, view: api.View) => void;
    /** Something else keeps the project busy. */
    blocked?: boolean;
    onexplored: (view: api.View) => void;
    onstudied: (study: number, view: api.View) => void;
  } = $props();

  let name = $state('Scenario 1');
  let criteria = $state<Draft[]>([blank()]);
  let zones = $state<number | null>(10);
  let compactness = $state(0.1);
  // Mixed goals need many starts. Every zoning is stored, so large maps get fewer.
  let runs = $state<number | null>(untrack(() => (view.areas <= 2000 ? 200 : 20)));
  let seed = $state<number | null>(1);
  let rule = $state<'rook' | 'queen'>('rook');
  let linkIslands = $state(false);
  let edits = $state.raw<api.LinkEdits>(untrack(() => view.link_edits));
  /** Earlier edits, to go back to. */
  let earlier = $state.raw<api.LinkEdits[]>([]);
  let tolerance = $state<number | null>(null);
  let maxSweeps = $state(1000);
  let card = $state<string | null>(null);
  let useCard = $state(false);
  let annealing = $state(true);
  let exactGroups = $state(true);
  let fewest = $state<number | null>(3);
  api.graphicsCard().then((name) => (card = name), () => {});

  // Choosing the number of zones. Blank limits mean the usual ones.
  let automatic = $state(false);
  let target = $state<number | null>(null);
  let lowest = $state<number | null>(null);
  let highest = $state<number | null>(null);
  let measure = $state<api.Range['measure']>('bic');
  let shuffles = $state<number | null>(untrack(() => (view.areas <= 2000 ? 19 : 5)));

  // Studying every possible zoning, for small maps.
  let x = $state<api.Variable>({ field: '', per: '' });
  let y = $state<api.Variable>({ field: '', per: '' });
  let size = $state('');
  /** Largest number of zones to study, or blank for only the one above. */
  let most = $state<number | null>(null);
  let counted = $state<{ zones: string; text: string }>();
  let studying = $state(false);

  let linkNote = $state('');
  let shape = $state<{ pieces: number; isolated: number; links: number }>();
  let cancelling = $state(false);
  let finished = $state(0);
  let planned = $state(0);
  let exploring = $state(false);
  let message = $state('');

  const NO_EDITS: api.LinkEdits = { linked: [], unlinked: [] };
  const numeric = $derived(view.fields.filter((f) => f.not_numeric < view.areas));
  const contiguity = $derived<api.Contiguity>({ rule, tolerance, link_islands: linkIslands, edits });
  const chosen = $derived(criteria.map(toCriterion));
  const totals = $derived(
    chosen.flatMap((c) => {
      const field = c.aim === 'equal-totals' && view.fields.find((f) => f.name === c.field);
      return field ? [field] : [];
    }),
  );

  const bySize = $derived(chosen.length === 1 && chosen[0].aim === 'equal-totals');
  const isModel = $derived(
    chosen.length === 1 && (chosen[0].aim === 'similar-values' || (chosen[0].aim === 'similar-rates' && !chosen[0].chi_square)),
  );
  const movesOnly = $derived(chosen.length === 1 && chosen[0].aim === 'moves-inside' && chosen[0].beyond_chance);
  /** The most zones that this version makes. */
  const allowed = $derived(Math.min(view.areas, view.most_zones ?? view.areas));
  const limit = $derived(`This web version makes up to ${api.show(view.most_zones ?? 0)} zones. For more, open the project in the desktop app.`);
  const usualLowest = $derived(Math.max(1, shape?.pieces ?? 1));
  const usualHighest = $derived(Math.min(allowed, Math.max(usualLowest + 1, Math.min(Math.max(100, Math.floor(view.areas / 50)), Math.round(view.areas / 4), Math.floor(view.areas / (2 * (fewest || 1)))))));
  const range = $derived<api.Range>({ lowest: lowest ?? usualLowest, highest: highest ?? usualHighest, measure, shuffles: shuffles ?? 0 });

  const settings = (zones: number): api.Spec => ({
    criteria: chosen, zones, compactness, runs: runs!, seed: seed!, max_sweeps: maxSweeps, contiguity,
    graphics_card: useCard && isModel ? card : null, annealing, exact_groups: exactGroups, fewest: fewest ?? 1, balance: true,
  });
  /** The most zones that the smallest allowed ones leave room for. */
  const room = $derived(Math.floor(view.areas / Math.max(fewest || 1, 1)));
  const mostWrong = $derived(most !== null && !(Number.isInteger(most) && most >= (zones ?? 1) && most <= room));
  const variable = (v: api.Variable) => (v.field ? { field: v.field, per: v.per || null } : null);
  /** What the number of possible zonings depends on. */
  const possible = $derived(JSON.stringify([zones, fewest, contiguity, most]));
  /** Everything a curve depends on, so that an old one is never shown for new settings.
      Curves are no longer made on a graphics card, and those that were are not used. */
  const identity = (spec: api.Spec, r: api.Range, card: string | null = null) =>
    JSON.stringify([
      toDrafts(spec.criteria).map((d) => ({ ...toCriterion(d), weight: d.weight.toFixed(6) })),
      spec.compactness, spec.runs, spec.seed, spec.max_sweeps,
      spec.contiguity.rule, spec.contiguity.tolerance, spec.contiguity.link_islands, spec.contiguity.edits ?? NO_EDITS,
      r.lowest, r.highest, r.measure, r.shuffles, card, spec.fewest, spec.criteria.length < 2 || spec.balance,
    ]);
  const wantsCurve = $derived(automatic && !bySize);
  const exploration = $derived.by(() => {
    if (!wantsCurve) return undefined;
    const wanted = identity(settings(1), range);
    return view.explorations.findLast((e) => identity(e.spec, e.range, e.spec.graphics_card ?? null) === wanted);
  });

  // A curve found earlier, as in a reopened project, starts with a number that is on it.
  $effect(() => {
    const curve = exploration;
    if (curve && !curve.curve.points.some((p) => p.zones === untrack(() => zones))) zones = api.startingNumber(curve);
  });

  $effect(() => {
    const total = bySize ? totals[0]?.total : undefined;
    if (automatic && total && target && target > 0) zones = Math.min(view.areas, Math.max(1, Math.round(total / target)));
  });

  let advice = $state<api.Advice>({ overlaps: [], skewed: [] });
  // Weights do not affect the advice, so moving one does not ask again.
  const advised = $derived(JSON.stringify(chosen.map((c) => ({ ...c, weight: 1 }))));
  $effect(() => {
    let stale = false;
    void view.fields;
    api.advice(JSON.parse(advised)).then(
      (found) => !stale && (advice = found),
      (e) => !stale && (message = String(e)),
    );
    return () => (stale = true);
  });

  // The first thing that stops a run, in words the user can act on.
  const problem = $derived.by(() => {
    if (!name.trim()) return 'Give the scenario a name.';
    const unfinished = chosen.findIndex((c) => (c.aim === 'moves-inside' ? !view.flows.some((f) => f.name === c.flows) : c.aim === 'similar-rates' ? !(c.cases && c.population) : !c.field));
    if (unfinished >= 0) {
      const what = chosen[unfinished].aim === 'moves-inside' ? 'the flows' : chosen[unfinished].aim === 'similar-rates' ? 'the cases and population fields' : 'a field';
      return `Choose ${what}${chosen.length > 1 ? ` for criterion ${unfinished + 1}` : ''}.`;
    }
    if (!runs || !Number.isInteger(runs) || runs < 1) return 'Random starts must be a whole number of 1 or more.';
    if (seed === null || !Number.isInteger(seed) || seed < 0) return 'The seed must be a whole number of 0 or more.';
    if (fewest === null || !Number.isInteger(fewest) || fewest < 1) return 'Fewest areas in a zone must be a whole number of 1 or more.';
    const most = Math.floor(view.areas / fewest);
    if (view.most_zones && ((wantsCurve && !exploration ? range.highest : zones) ?? 0) > view.most_zones) return limit;
    if (wantsCurve && !exploration) {
      if (!Number.isInteger(range.lowest) || !Number.isInteger(range.highest) || range.lowest < 1 || range.highest > view.areas || range.lowest >= range.highest)
        return `Try whole numbers from a lower to a higher, up to ${api.show(view.areas)}.`;
      if (range.highest > most) return `With at least ${fewest} areas in each zone, this map has room for ${api.show(most)} zones. Lower one of the numbers.`;
      if (shape && range.lowest < shape.pieces) return `This map needs at least ${shape.pieces} zones, or link its islands.`;
      if (isModel && !(Number.isInteger(range.shuffles) && range.shuffles >= 2)) return 'Shuffled maps must be a whole number of 2 or more.';
      return '';
    }
    if (wantsCurve && !zones) return 'Click a point on the curve to choose the number of zones.';
    if (automatic && bySize && !(target && target > 0)) return 'Give the total you want in each zone.';
    if (!zones || !Number.isInteger(zones) || zones < 1 || zones > view.areas) return `Zones must be a whole number from 1 to ${api.show(view.areas)}.`;
    if (zones > most) return `With at least ${fewest} areas in each zone, this map has room for ${api.show(most)} zones. Lower one of the numbers.`;
    if (shape && zones < shape.pieces) return `This map needs at least ${shape.pieces} zones, or link its islands.`;
    return '';
  });

  $effect(() => {
    let stale = false;
    const wanted = contiguity;
    shape = undefined;
    api.pieces(wanted).then(
      (found) => !stale && (shape = found),
      (e) => !stale && (message = String(e)),
    );
    return () => (stale = true);
  });

  /** `links` also brings back the links that this design used. */
  export function load(scenario: string, spec: api.Spec, links = false) {
    const used = spec.contiguity.edits ?? NO_EDITS;
    if (links && JSON.stringify(used) !== JSON.stringify(edits)) {
      changeEdits(used).catch((e) => (message = String(e)));
      linkNote = 'Your links were replaced by those of this result. Undo brings yours back.';
    }
    name = scenario;
    criteria = toDrafts(spec.criteria);
    ({ zones, compactness, runs, seed } = spec);
    maxSweeps = spec.max_sweeps;
    rule = spec.contiguity.rule;
    linkIslands = spec.contiguity.link_islands;
    tolerance = spec.contiguity.tolerance;
    useCard = !!spec.graphics_card;
    annealing = spec.annealing;
    exactGroups = spec.exact_groups;
    fewest = spec.fewest;
    // Bring back the curve this came from, if there is one.
    const curve = view.explorations.findLast(
      (e) => identity(e.spec, e.range, e.spec.graphics_card ?? null) === identity(spec, e.range) && e.curve.points.some((p) => p.zones === spec.zones),
    );
    automatic = !!curve;
    if (curve) ({ lowest, highest, measure, shuffles } = curve.range);
  }

  /** Clears choices of fields that are no longer in the project. */
  export function forget(names: string[]) {
    const gone = new Set(names);
    for (const d of criteria) {
      for (const k of ['field', 'per', 'cases', 'population'] as const) if (gone.has(d[k])) d[k] = '';
    }
    for (const v of [x, y]) {
      if (gone.has(v.field)) v.field = '';
      if (v.per && gone.has(v.per)) v.per = '';
    }
    if (gone.has(size)) size = '';
  }

  const whole = (v: number | null, least: number, otherwise: number) => (v !== null && Number.isInteger(v) && v >= least ? v : otherwise);
  /** Everything set here, for the assistant. Unfinished goals and wrong numbers are left out. */
  function holds(): api.Panel {
    const goals = chosen.filter((c) => (c.aim === 'moves-inside' ? c.flows : c.aim === 'similar-rates' ? c.cases && c.population : c.field));
    const spec = { ...settings(whole(zones, 1, 0)), criteria: goals, runs: whole(runs, 1, 50), seed: whole(seed, 0, 1), fewest: whole(fewest, 1, 1) };
    const finding = wantsCurve && !exploration && Number.isInteger(range.lowest) && Number.isInteger(range.highest) && range.lowest > 0;
    return $state.snapshot({ name, spec, find_between: finding ? [range.lowest, range.highest] : null }) as api.Panel;
  }
  /** As it was before anything was set or loaded. */
  const untouched = untrack(() => JSON.stringify(holds()));
  /** Nothing if all is as the app set it. */
  export const panel = () => {
    const now = holds();
    return JSON.stringify(now) === untouched ? null : now;
  };

  /** Replaces the edits of links, here and in the project. */
  async function changeEdits(next: api.LinkEdits, remember = true) {
    if (remember) earlier = [...earlier, edits];
    edits = next;
    linkNote = '';
    await api.setLinkEdits(next);
  }

  function undo() {
    const last = earlier.at(-1)!;
    earlier = earlier.slice(0, -1);
    changeEdits(last, false).catch((e) => (message = String(e)));
  }

  // Edits belong to a map with its rule and islands, so asking the engine keeps them right.
  async function editLink(areas: [number, number], link: boolean) {
    accept(await api.editLink(contiguity, areas, link));
  }

  /** Takes over edits that the engine made and saved. */
  function accept(next: api.LinkEdits) {
    if (JSON.stringify(next) === JSON.stringify(edits)) return;
    earlier = [...earlier, edits];
    edits = next;
    linkNote = '';
  }

  /** How areas are linked now, for zonings made elsewhere. */
  export const currentLinks = () => $state.snapshot(contiguity);

  /** Runs a job with progress shown, and reports what went wrong. */
  async function work(job: () => Promise<void>) {
    running = true;
    cancelling = false;
    finished = planned = 0;
    message = '';
    const timer = setInterval(async () => ([finished, planned] = await api.progress()), 150);
    try {
      await job();
    } catch (e) {
      message = String(e);
    }
    clearInterval(timer);
    running = exploring = studying = false;
  }

  async function designZones() {
    const done = await api.run(name, settings(zones!));
    if (done) onfinished(done.run, done.view);
    else message = 'Run cancelled. Nothing was saved from it.';
  }

  const find = () =>
    work(async () => {
      exploring = true;
      // Kept with the results, so that later changes to blank limits cannot hide the curve.
      ({ lowest, highest } = range);
      const next = await api.explore(name, settings(range.lowest), $state.snapshot(range));
      if (!next) {
        message = 'Cancelled. Nothing was saved from it.';
        return;
      }
      onexplored(next);
      const tried = next.explorations.at(-1);
      const suggested = tried?.suggested?.zones;
      zones = tried ? api.startingNumber(tried) : null;
      // One zone means no pattern was found, and there is nothing to design.
      if (!suggested || suggested === 1) return;
      exploring = false;
      finished = planned = 0;
      await designZones();
    });

  const countZonings = () =>
    work(async () => {
      studying = true;
      const wanted = possible;
      const counts = await api.count(settings(zones!), most);
      if (!counts || cancelling) return;
      const count = counts[0].zonings;
      const bytes = counts.reduce((sum, c) => sum + c.bytes, 0);
      const text = counts.length > 1 ? `${counts.map(({ zonings: c }, i) => `${zones! + i} zones: ${c === null ? 'too wide to count' : api.showCount(c)}`).join('; ')}. Up to a billion are all visited; of more, a fair random sample is drawn.`
        : count === null ? 'This map is too wide to count or sample its zonings. A study can only look for the best one.'
        : count === '0' ? 'No zoning meets these settings.'
        : `${api.showCount(count)} possible zonings. ${Number(count) <= 1e9 ? 'A study visits them all.' : 'Too many to visit, so a study draws a fair random sample.'}`;
      counted = { zones: wanted, text: count === '0' && counts.length === 1 ? text : `${text} Saving it adds ${api.showBytes(bytes)} to the project.` };
    });

  const study = () =>
    work(async () => {
      studying = true;
      const done = await api.study(name, settings(zones!), most, { x: variable(x), y: variable(y), size: size || null });
      if (done) onstudied(done.study, done.view);
      else message = 'Study cancelled. Nothing was saved from it.';
    });

  function stop() {
    cancelling = true;
    api.cancel();
  }
</script>

<fieldset disabled={running || blocked}>
  <section class="stack">
    <h2>Goals</h2>
    <label>
      <span>Scenario name</span>
      <input bind:value={name} list="scenarios" />
      <datalist id="scenarios">{#each view.scenarios as s (s.name)}<option value={s.name}></option>{/each}</datalist>
    </label>
    {#if !numeric.length && !view.flows.length}
      <p class="warning">This project has no numeric fields yet. Add some under Data above.</p>
    {:else}
      <Criteria bind:criteria fields={view.fields} flows={view.flows} areas={view.areas} />
    {/if}
    {#each advice.overlaps as [a, b, r] (`${a}-${b}`)}
      <p class="warning">Criteria {a + 1} and {b + 1} are closely related (correlation {r.toFixed(2)}), so what they share counts nearly twice. Consider lowering a weight or removing one.</p>
    {/each}
    {#each advice.skewed as i (i)}
      <p class="warning">{criteria.length > 1 ? `Criterion ${i + 1}` : 'This field'} has a few very large values that will rule the result. Consider using logarithms.</p>
    {/each}
  </section>

  <Links {ids} {contiguity} {shape} {edits} bind:rule bind:linkIslands bind:editor note={linkNote} canUndo={earlier.length > 0} busy={running} onedit={editLink} onload={async (path) => accept(await api.importLinks(contiguity, path))} onundo={undo} />

  <section class="stack">
    <h2>Zones</h2>
    <div class="choice" role="radiogroup" aria-label="How to choose">
      <label class="check"><input type="radio" bind:group={automatic} value={false} /><span>Set it myself</span></label>
      <label class="check"><input type="radio" bind:group={automatic} value={true} /><span>Find it for me</span></label>
    </div>
    {#if automatic && bySize}
      <label>
        <span>{totals[0]?.name ?? 'Total'} wanted in each zone</span>
        <input type="number" min="0" bind:value={target} />
        {#if target && totals[0] && zones}<span class="hint" style="font-weight: 400">Makes {api.show(zones)} zones</span>{/if}
      </label>
    {:else if automatic}
      <div class="row">
        <label><span>Try from</span><input type="number" min="1" max={view.areas} placeholder={String(usualLowest)} bind:value={lowest} /></label>
        <label><span>to</span><input type="number" min="2" max={view.areas} placeholder={String(usualHighest)} bind:value={highest} /></label>
        {#if isModel}<label><span>Judge by</span><select bind:value={measure}><option value="bic">BIC</option><option value="aic">AIC</option></select></label>{/if}
      </div>
      {#if exploration}
        <Curve {exploration} {zones} onpick={(z) => (zones = z)} />
        {#if exploration.suggested === null}
          {#if movesOnly}
            <p class="hint">The ring marks the lowest point, {api.startingNumber(exploration)} zones, where zones keep the most moves beyond chance. There is no statistical test for this goal, so no range is given. Click the curve to choose another.</p>
          {:else}
            <p class="hint">These goals have no statistical best number, so none is suggested. Look for where the curve stops falling quickly. Click a point to choose it.</p>
          {/if}
        {:else if exploration.suggested.zones === 1}
          <p class="warning">No grouping into zones beats chance, so these values show no regional pattern. You can still click a point to choose it.</p>
        {:else}
          <p class="hint">
            Suggested: {exploration.suggested.zones} zones.
            {#if exploration.suggested.from < exploration.suggested.to}Anything from {exploration.suggested.from} to {exploration.suggested.to} fits about as well, so choose what suits your purpose.{/if}
            Click the curve to choose another.
          </p>
          {#if exploration.curve.lucky}
            <p class="warning">{exploration.curve.lucky} of {exploration.range.shuffles} shuffled maps look this patterned too, so these zones may be down to chance.</p>
          {:else}
            <p class="hint">Real pattern: none of {exploration.range.shuffles} shuffled maps looks as strong.</p>
          {/if}
          {#if exploration.suggested.zones === exploration.range.lowest || exploration.suggested.zones === exploration.range.highest}
            <p class="warning">The suggestion is at the end of the range. Try a wider one.</p>
          {/if}
        {/if}
      {:else if isModel}
        <p class="hint">{measure === 'bic' ? 'BIC balances a good fit against many zones.' : 'AIC allows more zones than BIC.'} The same search on shuffled maps shows how much fit is luck, and that is taken off.</p>
      {:else}
        <p class="hint">Draws the score for each number of zones, for you to choose from.</p>
      {/if}
    {:else}
      <label>
        <span>Number of zones</span>
        <input type="number" min="1" max={view.areas} bind:value={zones} />
        {#if zones}
          {#each totals as t (t)}<span class="hint" style="font-weight: 400">About {api.show(t.total / zones)} {t.name} in each</span>{/each}
        {/if}
      </label>
    {/if}
    <label>
      <span>Fewest areas in a zone</span>
      <input type="number" min="1" max={view.areas} bind:value={fewest} />
      <span class="hint" style="font-weight: 400">Keeps out tiny zones made of one or two unusual areas. 1 sets no limit.</span>
    </label>
    <label>
      <span>Compact shapes: {compactness === 0 ? 'ignored' : compactness.toFixed(2)}</span>
      <input type="range" min="0" max="1" step="0.05" bind:value={compactness} />
      <span class="hint" style="font-weight: 400">0 ignores shape. 1 weighs shape as much as all the goals together.</span>
    </label>
    {#if card}
      <div>
        <label class="check"><input type="checkbox" bind:checked={useCard} disabled={!isModel} /><span>Use graphics card</span></label>
        <p class="hint">
          {#if isModel}{card}. Faster for large maps and many starts. Zones differ slightly from the processor's. Not used to find the number of zones.
          {:else}Only for one goal, of similar values or of similar rates without chi-square.{/if}
        </p>
      </div>
    {/if}
    <details>
      <summary>More settings</summary>
      <div class="stack" style="margin-top: 10px">
        <label><span>Random starts</span><input type="number" min="1" bind:value={runs} />{#if runs}<span class="hint" style="font-weight: 400">Every zoning found is kept. A run adds {api.showBytes(runs * view.start_bytes)} to the project.</span>{/if}</label>
        {#if wantsCurve && isModel}<label><span>Shuffled maps to compare with</span><input type="number" min="2" bind:value={shuffles} /></label>{/if}
        <label><span>Seed</span><input type="number" min="0" bind:value={seed} /></label>
        <div>
          <label class="check"><input type="checkbox" bind:checked={annealing} /><span>Improve the best starts</span></label>
          <p class="hint">Simulated annealing. Slower, but zones usually fit better. Not used to find the number of zones.</p>
        </div>
        <div>
          <label class="check"><input type="checkbox" bind:checked={exactGroups} /><span>Solve small groups of zones exactly</span></label>
          <p class="hint">Tries every way to redraw neighbouring zones with up to 24 areas in all. Helps when zones have about 12 areas or fewer. Not used to find the number of zones.</p>
        </div>
      </div>
    </details>
  </section>

  {#if view.can_study}
    <section class="stack">
      <h2>Every possible zoning</h2>
      <p class="hint">This map is small enough to study all the ways to divide it with the settings above: which is the best, and how much results depend on where the borders run.</p>
      {#snippet pick(label: string, v: api.Variable)}
        <div class="row">
          <label><span>{label}</span><select bind:value={v.field}><option value="">None</option>{#each numeric as f (f.name)}<option>{f.name}</option>{/each}</select></label>
          <label><span>Divide by</span><select bind:value={v.per} disabled={!v.field}><option value="">Nothing</option>{#each numeric as f (f.name)}<option>{f.name}</option>{/each}</select></label>
        </div>
      {/snippet}
      {@render pick('Compare', x)}
      {@render pick('with', y)}
      <label><span>Check zone sizes by</span><select bind:value={size}><option value="">Nothing</option>{#each numeric as f (f.name)}<option>{f.name}</option>{/each}</select></label>
      {#if size && x.field && y.field}<p class="hint">Correlations are given both with zones counting equally and weighted by {size}.</p>{/if}
      <label><span>Also every number of zones up to</span><input type="number" min={zones ?? 2} max={room} step="1" placeholder="Only the number above" bind:value={most} /></label>
      {#if mostWrong}<p class="warning">Choose a whole number from {zones} to {room}, or leave it blank.</p>{/if}
      {#if counted?.zones === possible}<p class="hint">{counted.text}</p>
      {:else}<p class="hint">Saving a study adds at most {api.showBytes(view.study_bytes)} to the project{most ? ' for each number of zones' : ''}, and usually far less. Count them for a closer figure.</p>{/if}
      <div class="row">
        <button onclick={countZonings} disabled={!!problem || !shape || mostWrong || (wantsCurve && !exploration)}>Count them</button>
        <button onclick={study} disabled={!!problem || !shape || mostWrong || (wantsCurve && !exploration)}>Study them</button>
      </div>
    </section>
  {/if}
</fieldset>

<div class="run stack">
  {#if running}
    <progress max={Math.max(planned, 1)} value={finished} aria-label="Searches finished"></progress>
    <div class="row" style="justify-content: space-between">
      <span class="hint">{studying ? (planned && finished >= planned ? 'Looking for a better one, and saving' : 'Studying all zonings') : exploring ? `Finding the number of zones: ${api.show(finished)} of ${api.show(planned)}` : !planned || finished < planned ? 'Designing zones' : 'Saving'}</span>
      <button onclick={stop} disabled={cancelling}>{cancelling ? 'Stopping' : 'Cancel'}</button>
    </div>
  {:else}
    {#if message}<p class="warning" role="alert">{message}</p>{/if}
    {#if problem}<p class="hint">{problem}</p>{/if}
    {#if runs && runs * view.start_bytes >= 1e8}<p class="hint">Saving this run adds {api.showBytes(runs * view.start_bytes)} to the project.</p>{/if}
    {#if wantsCurve && !exploration}
      <button class="primary" onclick={find} disabled={!!problem || !shape || blocked}>Find number of zones</button>
    {:else}
      <button class="primary" onclick={() => work(designZones)} disabled={!!problem || !shape || blocked}>Design {automatic && zones ? `${api.show(zones)} ` : ''}{automatic && zones === 1 ? 'zone' : 'zones'}</button>
    {/if}
  {/if}
</div>

<style>
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; }
  section { padding: 16px; border-bottom: 1px solid var(--line); }
  h2 { font-size: 15px; }
  .choice { display: flex; gap: 16px; flex-wrap: wrap; }
  input[type='radio'] { width: auto; margin: 0; accent-color: var(--accent); }
  summary { cursor: pointer; color: var(--accent); }
  .run { position: sticky; bottom: 0; padding: 12px 16px; background: var(--panel); border-top: 1px solid var(--line); margin-top: -1px; }
  section .row label { flex: 1; min-width: 0; }
  progress { width: 100%; accent-color: var(--accent); }
</style>
