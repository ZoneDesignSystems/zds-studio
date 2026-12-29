<script lang="ts">
  import * as api from './api';
  import BorderPanel from './BorderPanel.svelte';
  import Export from './Export.svelte';
  import { palette } from './palette';

  let {
    view, runId, rank, solutions, zoning, selected, busy, onrun, onrank, onselect, onreuse, onborders, onmessage,
  }: {
    view: api.View;
    runId: number;
    rank: number;
    solutions: api.Solution[];
    zoning: api.Zoning | undefined;
    selected: number | null;
    onrun: (id: number) => void;
    onrank: (rank: number) => void;
    /** Whether a design or study is running. */
    busy: boolean;
    onborders: (borders: api.Borders | undefined) => void;
    onselect: (zone: number | null) => void;
    onreuse: (run: api.Run) => void;
    onmessage: (text: string) => void;
  } = $props();

  const run = $derived(view.runs.find((r) => r.id === runId));
  const current = $derived(solutions.find((s) => s.rank === rank));
  const several = $derived((run?.spec.criteria.length ?? 0) > 1);
  const versus = (relative: number) => {
    // Only a perfect score is 100% better.
    const better = relative > 0 ? Math.min(99, Math.round(100 * (1 - relative))) : 100;
    return better >= 0 ? `${better}% better than random` : `${-better}% worse than random`;
  };
  const share = (v: number) => `${Math.round(100 * Math.min(1, Math.max(0, v)))}%`;
  const agreement = $derived.by(() => {
    if (!run?.variety || run.solutions < 2) return '';
    const { different, best } = run.variety;
    const starts = run.solutions;
    if (different === 1) return `All ${starts} starts found the same zoning.`;
    if (different === starts) return `All ${starts} starts found different zonings.`;
    return `${starts} starts found ${different} different zonings, and ${best === 1 ? 'one' : best} of them found the best.`;
  });
  const unsettled = $derived(solutions.filter((s) => !s.converged).length);

  // Column to sort by: -1 is the zone number.
  let sort = $state({ column: -1, down: false });
  const order = $derived.by(() => {
    if (!zoning) return [];
    const key = (z: number) => (sort.column < 0 ? z : (zoning.rows[z][sort.column] ?? 0));
    return zoning.rows.map((_, z) => z).sort((a, b) => (sort.down ? key(b) - key(a) : key(a) - key(b)));
  });
  const sortBy = (column: number) => (sort = { column, down: sort.column === column ? !sort.down : column >= 0 });
  const direction = (column: number) => (sort.column !== column ? undefined : sort.down ? 'descending' : 'ascending');

  let table = $state<HTMLElement>();
  $effect(() => {
    if (selected !== null) table?.querySelector(`[data-zone="${selected}"]`)?.scrollIntoView({ block: 'nearest' });
  });

  let exporting = $state(false);
</script>

<div class="results">
  <div class="stack top">
    <label>
      <span>Run</span>
      <select value={runId} onchange={(e) => onrun(Number(e.currentTarget.value))}>
        {#each view.runs.toReversed() as r (r.id)}
          <option value={r.id}>{r.id}. {r.scenario}, {r.spec.zones} zones, {new Date(r.created_at).toLocaleString('en-GB', { dateStyle: 'short', timeStyle: 'short' })}</option>
        {/each}
      </select>
    </label>
    <label>
      <span>Zoning</span>
      <select value={rank} onchange={(e) => onrank(Number(e.currentTarget.value))}>
        {#each solutions as s (s.rank)}
          <option value={s.rank}>{s.rank === 1 ? 'Best' : `Number ${s.rank}`}, score {api.showScore(s.score)}{s.same_as ? `, same as ${s.same_as === 1 ? 'best' : `number ${s.same_as}`}` : ''}</option>
        {/each}
      </select>
    </label>
    {#if zoning}
      <ul class="criteria">
        {#each zoning.criteria as c, i (i)}
          <li>
            <strong>{c.label}</strong>{#if several}<span class="hint">weight {(100 * c.weight).toFixed(0)}%</span>{/if}
            <p>{c.detail}{c.relative === null ? '' : `. ${versus(c.relative)}${c.reached === null ? '' : `, ${share(c.reached)} of its gain in a short search for this goal alone`}.`}</p>
          </li>
        {/each}
      </ul>
    {/if}
    {#if current}<p class="hint">Score {api.showScore(current.score)} (lower is better{several ? '; random zonings average 1' : ''}). Border between zones {api.show(current.border_length)} map units.{run?.spec.graphics_card ? ` Found with ${run.spec.graphics_card}.` : ''}</p>{/if}
    {#if agreement}<p class="hint">{agreement}</p>{/if}
    {#if unsettled}<p class="warning">{unsettled} starts stopped before settling, so better zonings may exist.</p>{/if}
    {#if run && api.hasFields(view, run.spec)}<BorderPanel of={{ run: runId }} {zoning} {busy} {onborders} {onmessage} />{/if}
    <div class="row">
      <button onclick={() => (exporting = true)} disabled={!zoning}>Export…</button>
      <button onclick={() => run && onreuse(run)}>Use these settings</button>
    </div>
  </div>
  <div class="table" bind:this={table}>
    {#if zoning}
      <table>
        <thead>
          <tr>
            <th aria-sort={direction(-1)}><button onclick={() => sortBy(-1)}>Zone</button></th>
            {#each zoning.headings as heading, i (i)}
              <th class="number" aria-sort={direction(i)}><button onclick={() => sortBy(i)}>{heading}</button></th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each order as z (z)}
            <tr data-zone={z} class={{ selected: selected === z }} onclick={() => onselect(selected === z ? null : z)}>
              <td><button class="zone" aria-pressed={selected === z}><i style:background={palette[zoning.colours[z]]}></i>{z + 1}</button></td>
              {#each zoning.rows[z] as v, i (i)}<td class="number">{api.show(v)}</td>{/each}
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
</div>

{#if exporting}<Export {runId} {rank} onclose={() => (exporting = false)} ondone={(text) => { exporting = false; onmessage(text); }} />{/if}

<style>
  .results { height: 100%; display: grid; grid-template-rows: auto minmax(0, 1fr); }
  .top { padding: 16px; border-bottom: 1px solid var(--line); }
  .criteria { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; max-height: 30vh; overflow: auto; }
  .criteria .hint { margin-left: 8px; }
  .criteria p { margin: 0; }
  .table { overflow: auto; }
  table { width: 100%; border-collapse: collapse; font-variant-numeric: tabular-nums; }
  th { position: sticky; top: 0; background: var(--panel); box-shadow: inset 0 -1px var(--line); text-align: left; }
  th button { width: 100%; padding: 8px 10px; border: 0; background: none; font-weight: 600; font-size: 13px; text-align: inherit; }
  th[aria-sort='ascending'] button::after { content: ' ↑'; }
  th[aria-sort='descending'] button::after { content: ' ↓'; }
  td { padding: 4px 10px; }
  .number { text-align: right; }
  tbody tr { cursor: pointer; }
  tbody tr:hover { background: var(--page); }
  tbody tr.selected { background: var(--selected); }
  .zone { display: flex; align-items: center; gap: 8px; padding: 0; border: 0; background: none; }
  .zone i { width: 12px; height: 12px; border-radius: 3px; }
</style>
