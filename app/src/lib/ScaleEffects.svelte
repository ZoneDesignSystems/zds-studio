<script lang="ts">
  import { save } from '$platform';
  import { untrack } from 'svelte';
  import * as api from './api';
  import ScaleChart from './ScaleChart.svelte';

  let { view, set, population, least, busy, comparing = $bindable(), contiguity, onview, onmessage }: {
    view: api.View;
    /** The flows chosen above, with their population field. */
    set: api.FlowSet;
    population: string | null;
    least: number;
    busy: boolean;
    comparing: boolean;
    /** How areas are linked in the design form. */
    contiguity: () => api.Contiguity;
    onview: (view: api.View) => void;
    onmessage: (text: string) => void;
  } = $props();

  const areas = untrack(() => view.areas);
  // About ten to forty numbers of zones, whatever the size of the map.
  const start = Math.min(10, Math.max(2, Math.floor(areas / 4)));
  let from = $state<number | null>(start);
  let to = $state<number | null>(Math.min(areas, 1000));
  let step = $state<number | null>(Math.max(1, Math.ceil((Math.min(areas, 1000) - start) / 400) * 10));
  let each = $state<number | null>(50);
  let source = $state('random');
  let model = $state<'' | 'likely' | api.ModelSpec['decay']>('power');
  let key = $state('G_CMI');
  let chosen = $state<number>();
  let error = $state('');
  let removing = $state(false);
  let stopping = $state(false);
  let [finished, planned] = $state([0, 0]);

  const own = $derived(view.scales.filter((s) => s.spec.flows === set.name));
  const scales = $derived(own.find((s) => s.id === chosen) ?? own.at(-1));
  const known = $derived(scales?.indicators.filter((i) => i.spreads.some((s) => s.defined)) ?? []);
  const indicator = $derived(known.find((i) => i.key === key) ?? known.find((i) => i.key === 'G_MEI') ?? known[0]);
  const run = $derived(view.runs.find((r) => String(r.id) === source));
  const whole = (v: number | null) => v !== null && Number.isInteger(v) && v > 0;
  const problem = $derived(
    run ? '' : ![from, to, step, each].every(whole) ? 'Fill in whole numbers above 0.'
      : from! < 2 || to! < from! || to! > areas ? `Numbers of zones go from 2 up to ${api.show(areas)}.` : each! > 10000 ? 'At most 10,000 zonings each.' : '',
  );
  const count = $derived(run ? run.solutions : problem ? 0 : (Math.floor((to! - from!) / step!) + 1) * each!);
  const title = (s: api.Scales) => {
    const c = s.spec.compared;
    return `${s.id}. ${c.kind === 'runs' ? `Run ${c.runs.join(', ')}` : `${c.from} to ${c.to} zones, ${c.each} each`}${s.spec.population ? `, ${s.spec.population}` : ''}${s.spec.model?.likely ? ', most likely beta' : ''}`;
  };

  async function compare() {
    comparing = true;
    stopping = false;
    error = '';
    finished = planned = 0;
    const timer = setInterval(async () => ([finished, planned] = await api.progress()), 200);
    try {
      const next = await api.compareScales({
        flows: set.name, population, least, model: model ? { decay: model === 'likely' ? 'power' : model, inside: false, likely: model === 'likely' } : null,
        compared: run ? { kind: 'runs', runs: [run.id] } : { kind: 'random', contiguity: contiguity(), from: from!, to: to!, step: step!, each: each!, seed: 1 },
      });
      if (next) {
        chosen = undefined;
        onview(next);
      } else error = 'Cancelled. Nothing was saved from it.';
    } catch (e) {
      error = String(e);
    }
    clearInterval(timer);
    comparing = false;
  }

  async function remove() {
    removing = false;
    try {
      onview(await api.removeScale(scales!.id));
      chosen = undefined;
    } catch (e) {
      error = String(e);
    }
  }

  async function write(every: boolean) {
    const path = await save({ title: 'Save', defaultPath: `scales_${scales!.id}${every ? '_values' : ''}.csv`, filters: [{ name: 'CSV table', extensions: ['csv'] }] });
    if (!path) return;
    try {
      await api.exportScale(scales!.id, every, path);
      onmessage(`Saved ${api.fileName(path)}.`);
    } catch (e) {
      error = String(e);
    }
  }
</script>

<section class="stack">
  <h2>Effect of the zones</h2>
  <p class="hint">How the indicators change with the number of zones, and between zonings with the same number.</p>
  <fieldset class="stack" disabled={busy}>
    {#if view.runs.length}
      <label>
        <span>Zonings to compare</span>
        <select bind:value={source}>
          <option value="random">Random ones</option>
          {#each view.runs.toReversed() as r (r.id)}<option value={String(r.id)}>All {api.show(r.solutions)} of run {r.id}, {r.spec.zones} zones</option>{/each}
        </select>
      </label>
    {/if}
    {#if !run}
      <div class="four">
        <label><span>From</span><input type="number" min="2" max={areas} bind:value={from} /></label>
        <label><span>To zones</span><input type="number" min="2" max={areas} bind:value={to} /></label>
        <label><span>Step</span><input type="number" min="1" bind:value={step} /></label>
        <label><span>Zonings</span><input type="number" min="1" max="10000" bind:value={each} title="Random zonings for each number of zones" /></label>
      </div>
    {/if}
    <label>
      <span>Distance model of each zoning</span>
      <select bind:value={model}><option value="power">Power of distance</option><option value="likely">Power, most likely beta</option><option value="exponential">Exponential</option><option value="">None, which is quicker</option></select>
    </label>
  </fieldset>
  {#if comparing}
    <progress max={Math.max(planned, 1)} value={finished} aria-label="Zonings measured"></progress>
    <div class="row">
      <span class="hint">{!planned ? 'Getting ready' : finished < planned ? `${api.show(finished)} of ${api.show(planned)} zonings` : 'Saving'}</span>
      <span class="space"></span>
      <button onclick={() => { stopping = true; api.cancel(); }} disabled={stopping}>{stopping ? 'Stopping' : 'Cancel'}</button>
    </div>
  {:else}
    {#if problem}<p class="hint">{problem}</p>{:else}<p class="hint">{api.show(count)} zonings{run ? '' : `: ${api.show(each!)} for each of ${api.show(count / each!)} numbers of zones`}. Saving them adds {api.showBytes((count / 1000) * view.scale_bytes)}.</p>{/if}
    <button onclick={compare} disabled={busy || !!problem}>Compare zonings</button>
  {/if}
  {#if error}<p class="warning" role="alert">{error}</p>{/if}

  {#if scales && indicator}
    {#if own.length > 1}
      <label>
        <span>Comparison</span>
        <select value={scales.id} onchange={(e) => { chosen = Number(e.currentTarget.value); removing = false; }}>{#each own.toReversed() as s (s.id)}<option value={s.id}>{title(s)}</option>{/each}</select>
      </label>
    {:else}<p>{title(scales).replace(/^\d+\. /, '')}</p>{/if}
    <label>
      <span>Indicator</span>
      <select value={indicator.key} onchange={(e) => (key = e.currentTarget.value)}>{#each known as i (i.key)}<option value={i.key}>{i.name}{i.unit ? ` (${i.unit})` : ''}</option>{/each}</select>
    </label>
    <ScaleChart {indicator} />
    {#if indicator.trend}
      <p class="hint">Slope against log10 of the number of zones, from {indicator.trend.from} zones: {api.showScore(indicator.trend.slope)}, R² {indicator.trend.r_squared.toFixed(4)}.</p>
    {/if}
    {#if indicator.spreads.some((s) => s.defined < s.zonings)}<p class="hint">Some zonings have no value for this and are left out.</p>{/if}
    {#if scales.spec.compared.kind === 'random'}
      <p class="hint">{scales.fair ? 'Every possible zoning was as likely as any other.' : 'Zones were grown from random areas, so some zonings are more likely than others.'}</p>
    {/if}
    <details>
      <summary>Table</summary>
      <div class="table">
        <table>
          <thead><tr><th>Zones</th><th>Mean</th><th>5%</th><th>Median</th><th>95%</th></tr></thead>
          <tbody>
            {#each indicator.spreads as s (s.zones)}<tr><td>{s.zones}</td>{#each [s.mean, s.percentiles[0], s.percentiles[2], s.percentiles[4]] as v, i (i)}<td>{v === null ? '' : api.showScore(v)}</td>{/each}</tr>{/each}
          </tbody>
        </table>
      </div>
    </details>
    <div class="row">
      <button onclick={() => write(false)} disabled={busy}>Save summary…</button>
      {#if scales.every_value}<button onclick={() => write(true)} disabled={busy} title="A row for every zoning and indicator">Save all values…</button>{/if}
    </div>
    {#if removing}
      <p class="warning">Remove this comparison from the project?</p>
      <div class="row"><button onclick={() => (removing = false)}>Keep it</button><button onclick={remove} disabled={busy}>Remove it</button></div>
    {:else}
      <button class="link" onclick={() => (removing = true)}>Remove this comparison</button>
    {/if}
  {/if}
</section>

<style>
  section { padding: 14px 16px; border-bottom: 1px solid var(--line); }
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; }
  h2 { font-size: 15px; }
  .four { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px; }
  .space { flex: 1; }
  .row button { flex: 1; padding-inline: 8px; }
  progress { width: 100%; accent-color: var(--accent); }
  summary { cursor: pointer; font-size: 12.5px; color: var(--accent); }
  .table { max-height: 220px; overflow: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 12.5px; font-variant-numeric: tabular-nums; }
  th, td { padding: 2px 6px; text-align: right; }
  button.link { justify-self: start; }
</style>
