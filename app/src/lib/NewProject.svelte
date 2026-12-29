<script lang="ts">
  import { open, saveProject, web } from '$platform';
  import * as api from './api';
  import Modal from './Modal.svelte';

  let { onclose, oncreated }: { onclose: () => void; oncreated: (view: api.View) => void } = $props();

  let map = $state('');
  let peek = $state<api.Peek>();
  let encoding = $state('');
  let crs = $state('');
  let id = $state('');
  let chosen = $state<string[]>([]);
  let error = $state('');
  let busy = $state(false);

  async function attempt(work: () => Promise<void>) {
    busy = true;
    error = '';
    try {
      await work();
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }

  const read = () =>
    attempt(async () => {
      peek = undefined;
      peek = await api.peekMap(map, encoding || null);
      id = '';
      chosen = [];
    });

  async function choose() {
    const path = await open({ title: 'Choose a map', filters: [{ name: 'Maps', extensions: ['shp', 'geojson', 'json', 'parquet', 'geoparquet'] }] });
    if (!path) return;
    map = path;
    encoding = '';
    await read();
  }

  async function create() {
    const name = api.fileName(map).replace(/\.[^.]+$/, '.gpkg');
    const path = await saveProject('Save the project as', name);
    if (!path) return;
    await attempt(async () =>
      oncreated(
        await api.createProject({ path, map, id_field: id || null, encoding: encoding || null, crs: crs.trim() || null, fields: chosen }),
      ),
    );
  }
</script>

<Modal title="New project" {onclose}>
  <div class="row">
    <button onclick={choose} disabled={busy}>Choose map…</button>
    <span class="hint">{map ? api.fileName(map) : web ? 'Shapefile (choose all its parts, or a .zip), GeoJSON or GeoParquet' : 'Shapefile, GeoJSON or GeoParquet'}</span>
  </div>

  {#if error}<p class="warning" role="alert">{error}</p>{/if}

  {#if map && map.toLowerCase().endsWith('.shp') && (error.includes('encoding') || encoding)}
    <div class="row">
      <label style="flex: 1">
        <span>Text encoding</span>
        <input bind:value={encoding} placeholder="windows-1253" />
      </label>
      <button onclick={read} disabled={busy || !encoding} style="align-self: end">Read again</button>
    </div>
  {/if}

  {#if peek}
    <p class="hint">{api.show(peek.rows)} areas. Coordinates: {peek.crs ?? 'not stated in the file'}</p>
    <label>
      <span>Area code</span>
      <select bind:value={id}>
        <option value="">Number the areas from 1</option>
        {#each peek.fields.filter((f) => f.unique) as f (f.name)}<option>{f.name}</option>{/each}
      </select>
      <span class="hint" style="font-weight: 400">Used to join tables. Only fields with a different value for every area are listed.</span>
    </label>
    <div class="stack" style="gap: 4px">
      <div class="row" style="justify-content: space-between">
        <strong>Fields to copy into the project</strong>
        <button class="link" onclick={() => (chosen = chosen.length === peek!.fields.length ? [] : peek!.fields.map((f) => f.name))}>
          {chosen.length === peek.fields.length ? 'Clear all' : 'Choose all'}
        </button>
      </div>
      <div class="fields">
        {#each peek.fields as f (f.name)}
          <label class="check"><input type="checkbox" value={f.name} bind:group={chosen} /><span>{f.name}</span></label>
        {/each}
      </div>
    </div>
    {#if !peek.crs}
      <label>
        <span>Coordinate system</span>
        <input bind:value={crs} placeholder="EPSG:27700" />
        <span class="hint" style="font-weight: 400">Needed to show streets. You can leave it empty.</span>
      </label>
    {/if}
  {/if}

  <div class="actions">
    <button onclick={onclose}>Cancel</button>
    <button class="primary" onclick={create} disabled={busy || !peek}>{web ? 'Create project' : 'Create project…'}</button>
  </div>
</Modal>
