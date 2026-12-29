<script lang="ts">
  import { open } from '$platform';
  import { onMount } from 'svelte';
  import * as api from './api';
  import Modal from './Modal.svelte';
  import SheetChoice from './SheetChoice.svelte';

  let { from, view, onclose, onadded }: {
    from: 'map' | 'csv';
    view: api.View;
    onclose: () => void;
    onadded: (view: api.View, message: string) => void;
  } = $props();

  // The first source is always the map the project was made from.
  const original = $derived(view.sources[0]);

  let path = $state('');
  let encoding = $state('');
  let sheets = $state<api.Sheet[]>([]);
  let sheet = $state('');
  let peek = $state<api.Peek>();
  let key = $state('');
  let chosen = $state<string[]>([]);
  let error = $state('');
  let busy = $state(false);

  /** The project's own map lines up by itself, so it needs no code field. */
  const aligned = $derived(from === 'map' && path === original.path && original.state === 'unchanged');
  const held = $derived(new Set(view.fields.map((f) => f.name.toLowerCase())));
  const offered = $derived(
    peek?.fields.filter(
      (f) =>
        !held.has(f.name.toLowerCase()) &&
        !held.has(`${f.name}_source`.toLowerCase()) &&
        (aligned || f.name !== key) &&
        // Maps offer their numeric fields; a CSV may also bring labels.
        (from === 'csv' || f.not_numeric < peek!.rows),
    ) ?? [],
  );

  onMount(() => {
    if (from !== 'map') return;
    encoding = view.map_encoding ?? '';
    if (original.state !== 'missing') {
      path = original.path;
      read();
    }
  });

  async function read() {
    busy = true;
    peek = undefined;
    chosen = [];
    error = '';
    try {
      peek = from === 'map' ? await api.peekMap(path, encoding || null) : await api.peekTable(path, sheet || null);
      const unique = peek.fields.filter((f) => f.unique).map((f) => f.name);
      key = unique.find((n) => n === original.key) ?? unique[0] ?? '';
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  async function choose() {
    const picked = await open(
      from === 'map'
        ? { title: 'Choose a map', filters: [{ name: 'Maps', extensions: ['shp', 'geojson', 'json', 'parquet', 'geoparquet'] }] }
        : { title: 'Choose a table', filters: [{ name: 'CSV and Excel tables', extensions: ['csv', 'txt', 'xlsx', 'xlsm', 'xlsb', 'xls', 'ods'] }] },
    );
    if (!picked) return;
    path = picked;
    peek = undefined;
    chosen = [];
    error = '';
    try {
      sheets = from === 'csv' ? await api.sheets(path) : [];
    } catch (e) {
      sheets = [];
      error = String(e);
      return;
    }
    sheet = '';
    // With several sheets, one has to be chosen first.
    if (sheets.length < 2) await read();
  }

  async function add() {
    busy = true;
    error = '';
    // Only what is still on offer: changing the code field can remove one.
    const fields = offered.map((f) => f.name).filter((n) => chosen.includes(n));
    try {
      const { view: next, summary } = await api.addFields(path, sheet || null, aligned ? null : key, encoding || null, fields);
      const gaps = [];
      if (summary.unmatched_units) gaps.push(`${api.show(summary.unmatched_units)} areas have no row in the file`);
      if (summary.unmatched_rows) gaps.push(`${api.show(summary.unmatched_rows)} rows match no area`);
      onadded(next, `Added ${fields.length} field${fields.length === 1 ? '' : 's'}. ${gaps.length ? gaps.join('; ') + '.' : 'Every area matched.'}`);
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<Modal title={from === 'map' ? 'Add fields from a map file' : 'Add a table'} {onclose}>
  <div class="row">
    <button onclick={choose} disabled={busy}>{path ? 'Choose another file…' : 'Choose file…'}</button>
    <span class="hint">{path ? api.fileName(path) : from === 'map' ? 'Shapefile, GeoJSON or GeoParquet' : 'A CSV or Excel table with a column of area codes'}</span>
  </div>
  {#if from === 'map' && path === original.path && original.state === 'changed'}
    <p class="hint">This file has changed since the project was made, so its areas are matched by code.</p>
  {/if}
  {#if error}<p class="warning" role="alert">{error}</p>{/if}
  {#if path.toLowerCase().endsWith('.shp') && !peek && (error.includes('encoding') || encoding)}
    <div class="row">
      <label style="flex: 1"><span>Text encoding</span><input bind:value={encoding} placeholder="windows-1253" /></label>
      <button onclick={read} disabled={busy || !encoding} style="align-self: end">Read again</button>
    </div>
  {/if}
  <SheetChoice {sheets} bind:sheet onchoose={read} {busy} />
  {#if peek}
    {#if !aligned}
      <label>
        <span>Field with the area codes</span>
        <select bind:value={key}>
          {#each peek.fields.filter((f) => f.unique) as f (f.name)}<option>{f.name}</option>{/each}
        </select>
      </label>
    {/if}
    {#if offered.length}
      <div class="stack" style="gap: 4px">
        <strong>{from === 'map' ? 'Numeric fields to add' : 'Columns to add'}</strong>
        <div class="fields">
          {#each offered as f (f.name)}
            <label class="check">
              <input type="checkbox" value={f.name} bind:group={chosen} />
              <span>{f.name}{from === 'map' && f.not_numeric ? ` (${api.show(f.not_numeric)} missing)` : ''}</span>
            </label>
          {/each}
        </div>
      </div>
    {:else}
      <p class="hint">{from === 'map' ? 'This project already has every numeric field in the file.' : 'This project already has every column in the table.'}</p>
    {/if}
  {/if}
  <div class="actions">
    <button onclick={onclose}>Cancel</button>
    <button class="primary" onclick={add} disabled={busy || !offered.some((f) => chosen.includes(f.name)) || (!aligned && !key)}>Add fields</button>
  </div>
</Modal>
