<script lang="ts">
  import { open } from '$platform';
  import * as api from './api';
  import Modal from './Modal.svelte';
  import SheetChoice from './SheetChoice.svelte';

  let { view, onclose, onadded }: { view: api.View; onclose: () => void; onadded: (view: api.View, message: string) => void } = $props();

  let path = $state('');
  let name = $state('');
  let peek = $state.raw<api.FlowPeek>();
  let options = $state<api.FlowOptions>({
    origin: null, destination: null, movers: null, code_field: null, swap: false, leave_out: false, add_repeats: false, zero_negatives: false, population: null,
  });
  let sheets = $state<api.Sheet[]>([]);
  let sheet = $state('');
  let error = $state('');
  let busy = $state(false);
  let replace = $state(false);

  const report = $derived(peek?.report);
  const taken = $derived(view.flows.some((f) => f.name === name.trim()));
  const counts = $derived(view.fields.filter((f) => !f.not_numeric));
  const ready = $derived(
    !!report && !!name.trim() && (!taken || replace) && (!report.outside.length || options.leave_out) && (!report.repeats || options.add_repeats) && (!report.negatives || options.zero_negatives));

  async function read() {
    busy = true;
    error = '';
    try {
      peek = await api.lookAtFlows(path, { ...options, sheet: sheet || null });
      options.code_field = peek.code_field;
      error = peek.error ?? '';
    } catch (e) {
      peek = undefined;
      error = String(e);
    }
    busy = false;
  }

  async function choose() {
    const picked = await open({ title: 'Choose a file of flows', filters: [{ name: 'Tables of flows', extensions: ['csv', 'txt', 'flw', 'xlsx', 'xlsm', 'xlsb', 'xls', 'ods'] }] });
    if (!picked) return;
    path = picked;
    name = api.fileName(picked).replace(/\.[^.]+$/, '');
    peek = undefined;
    error = '';
    sheet = '';
    try {
      sheets = await api.sheets(path);
    } catch (e) {
      sheets = [];
      error = String(e);
      return;
    }
    // With several sheets, one has to be chosen first.
    if (sheets.length < 2) await start();
  }

  /** Reads a new file or sheet, without what was chosen for the one before. */
  async function start() {
    options = { ...options, origin: null, destination: null, movers: null, code_field: null, swap: false, leave_out: false, add_repeats: false, zero_negatives: false };
    await read();
  }

  function pick(which: 'origin' | 'destination' | 'movers', column: string) {
    // The other two stay as they were found.
    const found = report?.columns;
    options = { ...options, origin: options.origin ?? found?.[0] ?? null, destination: options.destination ?? found?.[1] ?? null, movers: options.movers ?? found?.[2] ?? null, [which]: column };
    if (options.origin && options.destination && options.movers) read();
  }

  async function add() {
    busy = true;
    error = '';
    try {
      const next = await api.addFlows(name, path, { ...options, sheet: sheet || null }, replace);
      onadded(next, `Added ${api.show(report!.between)} movers between areas as ${name.trim()}.`);
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<Modal title="Add migration flows" {onclose}>
  <div class="row">
    <button onclick={choose} disabled={busy}>{path ? 'Choose another file…' : 'Choose file…'}</button>
    <span class="hint">{path ? api.fileName(path) : 'A list of origin, destination and movers, or a square table with origins as rows'}</span>
  </div>
  <SheetChoice {sheets} bind:sheet onchoose={start} {busy} />
  {#if busy}<p class="hint" role="status">Reading the file</p>{/if}
  {#if error}<p class="warning" role="alert">{error}</p>{/if}
  {#if peek && (report?.columns || (!report && peek.columns.length <= 40))}
    <div class="three">
      {#each ['origin', 'destination', 'movers'] as const as which, i (which)}
        <label>
          <span>{['From', 'To', 'Movers'][i]}</span>
          <select value={options[which] ?? report?.columns?.[i] ?? ''} onchange={(e) => pick(which, e.currentTarget.value)} disabled={busy}>
            {#if !report}<option value="" disabled>Choose</option>{/if}
            {#each peek.columns as column, at (at)}<option>{column}</option>{/each}
          </select>
        </label>
      {/each}
    </div>
  {:else if report}
    <p class="hint">
      A square table. {options.swap ? 'Columns' : 'Rows'} are taken as origins.
      {report.corner ? `Its corner says “${report.corner}”. If that means the other way round, swap the directions.` : ''}
    </p>
  {/if}
  {#if peek}
    <label>
      <span>The file's codes are</span>
      <select value={options.code_field ?? ''} onchange={(e) => { options.code_field = e.currentTarget.value || null; read(); }} disabled={busy}>
        <option value="">the area ids</option>
        {#each view.fields.filter((f) => f.unique) as f (f.name)}<option value={f.name}>in the field {f.name}</option>{/each}
      </select>
    </label>
  {/if}
  {#if report}
    <div class="says">
      <ul>{#each report.largest as [from, to, movers] (from + '|' + to)}<li>{api.show(movers)} moved from {from} to {to}</li>{/each}</ul>
      <button onclick={() => { options.swap = !options.swap; read(); }} disabled={busy}>Swap directions</button>
    </div>
    <p class="hint">
      {api.show(report.between)} movers between areas and {api.show(report.inside)} inside {api.show(report.inside_areas)} areas.
      {api.show(report.both_ways)} pairs have flows both ways and {api.show(report.one_way)} one way only.
      {report.unused_areas ? `${api.show(report.unused_areas)} areas have no flow.` : ''}
      {report.blanks ? `${api.show(report.blanks)} empty cells count as 0.` : ''}
    </p>
    {#if report.outside.length}
      <div class="warning stack">
        <span>{report.outside.length === 1 ? '1 code is' : `${api.show(report.outside.length)} codes are`} not on the map, with {api.show(report.total - report.between - report.inside)} movers in all. The largest:</span>
        <ul>{#each report.outside.slice(0, 5) as o (o.code + o.is_origin)}<li>{o.is_origin ? 'From' : 'To'} {o.label || o.code}: {api.show(o.movers)}</li>{/each}</ul>
        <label class="check"><input type="checkbox" bind:checked={options.leave_out} /><span>Leave them out</span></label>
      </div>
    {/if}
    {#if report.repeats}
      <div class="warning stack">
        <span>{api.show(report.repeats)} rows repeat an earlier origin and destination.</span>
        <label class="check"><input type="checkbox" bind:checked={options.add_repeats} /><span>Add them up</span></label>
      </div>
    {/if}
    {#if report.negatives}
      <div class="warning stack">
        <span>{api.show(report.negatives)} flows are below 0, down to {api.show(report.lowest)}.</span>
        <label class="check"><input type="checkbox" bind:checked={options.zero_negatives} /><span>Take them as 0</span></label>
      </div>
    {/if}
    <label><span>Name</span><input bind:value={name} /></label>
    {#if taken}<label class="check"><input type="checkbox" bind:checked={replace} /><span>Replace the flows that already have this name</span></label>{/if}
    <label>
      <span>Population, for rates</span>
      <select bind:value={options.population}>
        <option value={null}>None</option>
        {#each counts as f (f.name)}<option value={f.name}>{f.name}</option>{/each}
      </select>
    </label>
  {/if}
  <div class="actions">
    <button onclick={onclose}>Cancel</button>
    <button class="primary" onclick={add} disabled={busy || !ready}>Add flows</button>
  </div>
</Modal>

<style>
  .three { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 8px; }
  .says { display: flex; gap: 12px; align-items: center; justify-content: space-between; }
  .says button { flex: none; }
  ul { margin: 0; padding: 0; list-style: none; display: grid; gap: 3px; }
</style>
