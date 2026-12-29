<script lang="ts">
  import { save } from '$platform';
  import * as api from './api';
  import Modal from './Modal.svelte';

  let { view, shown, onclose, ondone }: {
    view: api.View;
    /** The result on the map, whose zones can get their totals in a lite copy. */
    shown: { run: number; rank: number } | undefined;
    onclose: () => void;
    ondone: (message: string) => void;
  } = $props();

  let kind = $state<'full' | 'lite' | 'both'>('full');
  let everyZoning = $state(false);
  let withTotals = $state(true);
  let least = $state<number | null>(10);
  let found = $state.raw<api.Revealing>();
  let error = $state('');
  let busy = $state(false);

  const lite = $derived(kind !== 'full');
  const spec = $derived(view.runs.find((r) => r.id === shown?.run)?.spec);
  const canTotal = $derived(!!shown && !!spec && api.hasFields(view, spec));
  const totals = $derived<[number, number] | null>(canTotal && withTotals ? [shown!.run, shown!.rank] : null);

  $effect(() => {
    found = undefined;
    if (!lite || !totals) return;
    let stale = false;
    api.revealingTotals(...totals, least ?? 0).then((answer) => { if (!stale) found = answer; }, (e) => { if (!stale) error = String(e); });
    return () => (stale = true);
  });

  async function write() {
    const name = api.fileName(view.path).replace(/\.gpkg$/i, '');
    const path = await save({ title: 'Export project', defaultPath: `${name}_${kind === 'lite' ? 'lite' : 'full'}.gpkg`, filters: [{ name: 'ZDS project', extensions: ['gpkg'] }] });
    if (!path) return;
    const second = path.replace(/(_full)?\.gpkg$/i, '') + '_lite.gpkg';
    busy = true;
    error = '';
    try {
      await api.copyProject(lite && kind !== 'both' ? null : path, kind === 'full' ? null : kind === 'both' ? second : path, { every_zoning: everyZoning, totals });
      ondone(`Exported ${api.fileName(path)}${kind === 'both' ? ` and ${api.fileName(second)}` : ''}.`);
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<Modal title="Export project" {onclose}>
  <fieldset class="stack">
    <legend>What to save</legend>
    <label class="check"><input type="radio" bind:group={kind} value="full" /><span>Full: everything, with the source data</span></label>
    <label class="check"><input type="radio" bind:group={kind} value="lite" /><span>Lite: map, settings, migration flows and results, without the imported fields</span></label>
    <label class="check"><input type="radio" bind:group={kind} value="both" /><span>Both, as two files</span></label>
  </fieldset>
  {#if lite}
    <fieldset class="stack">
      <legend>In the lite file</legend>
      {#if canTotal}
        <label class="check"><input type="checkbox" bind:checked={withTotals} /><span>Totals for the zones on the map now (run {shown!.run}{shown!.rank > 1 ? `, number ${shown!.rank}` : ''})</span></label>
        {#if withTotals}
          <label><span>Warn if a total is below</span><input type="number" min="1" step="1" bind:value={least} /></label>
          {#if found?.single}<p class="warning" role="alert">{found.single} {found.single === 1 ? 'zone has' : 'zones have'} only one area, so the totals there are source data.</p>{/if}
          {#each found?.small ?? [] as s (s.field)}
            <p class="warning" role="alert">{s.zones} {s.zones === 1 ? 'zone has' : 'zones have'} a total of {s.field} below {least}. Such small numbers can point to single people.</p>
          {/each}
        {/if}
      {/if}
      <label class="check"><input type="checkbox" bind:checked={everyZoning} /><span>Every zoning, not only the best of each run and study</span></label>
      {#if everyZoning}<p class="warning">On a small map, the source data can be worked out from the scores of many zonings.</p>{/if}
    </fieldset>
  {/if}
  {#if error}<p class="warning" role="alert">{error}</p>{/if}
  <div class="actions">
    <button onclick={onclose}>Cancel</button>
    <button class="primary" onclick={write} disabled={busy}>{busy ? 'Saving' : 'Save as…'}</button>
  </div>
</Modal>

<style>
  fieldset { border: 0; margin: 0; padding: 0; min-width: 0; }
  legend { padding: 0 0 6px; font-weight: 600; }
  input[type='radio'] { width: auto; margin: 0; accent-color: var(--accent); }
</style>
