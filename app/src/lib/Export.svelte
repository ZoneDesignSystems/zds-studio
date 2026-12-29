<script lang="ts">
  import { save } from '$platform';
  import * as api from './api';
  import Modal from './Modal.svelte';

  let { runId, rank, onclose, ondone }: {
    runId: number;
    rank: number;
    onclose: () => void;
    ondone: (message: string) => void;
  } = $props();

  const formats = {
    gpkg: 'GeoPackage',
    shp: 'Shapefile',
    parquet: 'GeoParquet',
    csv: 'CSV table, without shapes',
  };
  let content = $state<'areas' | 'zones'>('zones');
  let format = $state<keyof typeof formats>('gpkg');
  let error = $state('');
  let busy = $state(false);

  async function write() {
    const name = `run_${runId}${rank > 1 ? `_number_${rank}` : ''}_${content}.${format}`;
    const path = await save({ title: 'Export', defaultPath: name, filters: [{ name: formats[format], extensions: [format] }] });
    if (!path) return;
    busy = true;
    error = '';
    try {
      await api.exportZoning(runId, rank, content, path);
      ondone(`Exported ${api.fileName(path)}.`);
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<Modal title="Export this zoning" {onclose}>
  <label>
    <span>What to save</span>
    <select bind:value={content}>
      <option value="zones">Zones, merged into single shapes</option>
      <option value="areas">Areas, with their zone numbers</option>
    </select>
    <span class="hint" style="font-weight: 400">
      {content === 'zones' ? 'With the number of areas, and totals of the fields used as goals.' : 'With area codes, and none of the other fields.'}
    </span>
  </label>
  <label>
    <span>Format</span>
    <select bind:value={format}>
      {#each Object.entries(formats) as [value, name] (value)}<option {value}>{name}</option>{/each}
    </select>
  </label>
  {#if error}<p class="warning" role="alert">{error}</p>{/if}
  <div class="actions">
    <button onclick={onclose}>Cancel</button>
    <button class="primary" onclick={write} disabled={busy}>{busy ? 'Saving' : 'Save as…'}</button>
  </div>
</Modal>
