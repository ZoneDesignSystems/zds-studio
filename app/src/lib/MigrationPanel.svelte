<script lang="ts">
  import { save } from '$platform';
  import { untrack } from 'svelte';
  import * as api from './api';
  import DistanceModel from './DistanceModel.svelte';
  import ScaleEffects from './ScaleEffects.svelte';
  import { firstChoice, groups, scaleFor, type Overlay } from './migration';
  import { theme } from './theme.svelte';

  let { view, zones, selected, busy, comparing = $bindable(), contiguity, onselect, onoverlay, onview, onmessage }: {
    view: api.View;
    /** The zoning shown last, if any. */
    zones: api.Places | undefined;
    selected: number | null;
    /** A search is running, so the project cannot answer. */
    busy: boolean;
    /** Set while zonings are compared here. */
    comparing: boolean;
    contiguity: () => api.Contiguity;
    onselect: (place: number | null) => void;
    onoverlay: (overlay: Overlay | undefined) => void;
    onview: (view: api.View) => void;
    onmessage: (text: string) => void;
  } = $props();

  let chosen = $state(untrack(() => view.flows.at(-1)?.name ?? ''));
  let byZone = $state(untrack(() => !!zones));
  let least = $state(1);
  let key = $state('');
  let arrows = $state(true);
  let most = $state(50);
  let found = $state.raw<api.Migration>();
  let flows = $state.raw<api.Flow[]>([]);
  let error = $state('');
  let working = $state(false);
  let removing = $state(false);
  let content = $state<'system' | 'places' | 'long' | 'shown' | 'flows'>('system');

  // Flows that were just added are shown.
  let newest = untrack(() => view.flows.at(-1)?.id ?? 0);
  $effect(() => {
    const last = view.flows.at(-1);
    if (last && last.id > newest) chosen = last.name;
    newest = last?.id ?? 0;
  });

  const set = $derived(view.flows.find((f) => f.name === chosen) ?? view.flows.at(-1));
  const population = $derived(view.fields.find((f) => f.name.toLowerCase() === set?.options.population?.toLowerCase() && !f.not_numeric)?.name ?? null);
  const places = $derived<api.Places>(byZone && zones ? zones : { kind: 'areas' });
  const wanted = $derived(set && least > 0 ? JSON.stringify({ flows: set.name, id: set.id, population, least, places }) : '');

  /** What is set here, for the assistant. */
  export function now() {
    return set && {
      flows: set.name, population, zones: byZone && !!zones, least: least > 0 ? least : 1, indicator: shown?.name,
      place: selected !== null && found && selected < found.names.length ? name(selected) : undefined,
    };
  }

  /** Shows what the assistant measured. `zones` must be those of its run already. */
  export function look(sight: api.Sight) {
    chosen = sight.flows;
    byZone = sight.places.kind !== 'areas';
    if (sight.indicator) key = sight.indicator;
    removing = false;
  }

  // Work out the indicators anew when a choice changes.
  $effect(() => {
    if (!wanted || busy) return;
    const now = wanted;
    working = true;
    error = '';
    untrack(async () => {
      const { id: _, ...request } = JSON.parse(now);
      try {
        const next = await api.migration(request);
        if (now !== wanted) return;
        // A place means something else once the areas are grouped otherwise.
        if (JSON.stringify(next.wanted.places) !== JSON.stringify(found?.wanted.places)) onselect(null);
        if (!key || (key === 'L_NMB' && next.wanted.population) || (key === 'L_NMR' && !next.wanted.population)) key = firstChoice(next);
        found = next;
      } catch (e) {
        if (now !== wanted) return;
        found = undefined;
        error = String(e);
      }
      working = false;
    });
  });

  const count = $derived(Math.max(1, Math.min(2000, Math.round(most) || 1)));
  $effect(() => {
    if (!found || busy || !arrows) {
      flows = [];
      return;
    }
    const [now, place] = [found, selected];
    let stale = false;
    api.largestFlows(count, place).then((next) => { if (!stale && now === found) flows = next; }).catch((e) => (error = String(e)));
    return () => (stale = true);
  });

  const shown = $derived(found?.local.find((i) => i.key === key));
  const scale = $derived(shown && scaleFor(shown.values, theme.name));
  const unitText = (unit: string) => (unit === '%' ? '%' : unit && unit !== '0 to 1' ? ` ${unit}` : '');
  const text = (value: number | null, unit: string) => (value === null ? 'no data' : api.show(value) + unitText(unit));
  const zoned = $derived(!!found && found.wanted.places.kind !== 'areas');
  const name = (place: number) => (zoned ? `Zone ${found!.names[place]}` : found!.names[place]);

  $effect(() => {
    if (!found || !shown || !scale) return onoverlay(undefined);
    const [f, i, isZoned] = [found, shown, zoned];
    onoverlay({
      zone_of: f.zone_of, zones: isZoned, shades: i.values.map(scale.shade), flows, middle: f.middle, place: flows.length ? selected : null,
      name: (p) => (isZoned ? `Zone ${f.names[p]}` : f.names[p]),
      text: (p) => `${i.name}: ${text(i.values[p], i.unit)}`,
    });
  });

  const byKey = $derived(new Map(found?.system.map((i) => [i.key, i])));

  async function choosePopulation(field: string | null) {
    try {
      onview(await api.setFlowPopulation(set!.name, field));
    } catch (e) {
      error = String(e);
    }
  }

  async function remove() {
    removing = false;
    try {
      onview(await api.removeFlows(set!.name));
    } catch (e) {
      error = String(e);
    }
  }

  async function write() {
    const lines = content === 'shown' || content === 'flows';
    const table = { name: 'CSV table', extensions: ['csv'] };
    const maps = [{ name: 'GeoPackage', extensions: ['gpkg'] }, { name: 'Shapefile', extensions: ['shp'] }, { name: 'GeoParquet', extensions: ['parquet'] }, table];
    const filters = content === 'places' ? maps : content === 'shown' ? [{ name: 'GeoJSON lines', extensions: ['geojson'] }, table] : [table];
    const what = { system: 'indicators', places: zoned ? 'zones' : 'areas', long: zoned ? 'zones_long' : 'areas_long', shown: 'arrows', flows: 'flows' }[content];
    const path = await save({ title: 'Save', defaultPath: `migration_${set!.name.replace(/[\\/:*?"<>|]/g, '_')}_${what}.${filters[0].extensions[0]}`, filters });
    if (!path) return;
    error = '';
    try {
      await api.saveMigration(
        lines ? { content: 'flows', most: content === 'shown' ? count : null, place: content === 'shown' ? selected : null }
          : content === 'system' ? { content: 'system' } : { content: 'places', long: content === 'long' }, path);
      onmessage(`Saved ${api.fileName(path)}.`);
    } catch (e) {
      error = String(e);
    }
  }
</script>

<div class="panel">
  <section class="stack">
    <div class="two">
      <label>
        <span>Flows</span>
        <select value={set?.name} onchange={(e) => { chosen = e.currentTarget.value; removing = false; }}>
          {#each view.flows as f (f.id)}<option>{f.name}</option>{/each}
        </select>
      </label>
      <label>
        <span>Population, for rates</span>
        <select value={population ?? ''} onchange={(e) => choosePopulation(e.currentTarget.value || null)} disabled={busy}>
          <option value="">None</option>
          {#each view.fields.filter((f) => !f.not_numeric) as f (f.name)}<option>{f.name}</option>{/each}
        </select>
      </label>
    </div>
    {#if zones}
      <div class="modes" role="group" aria-label="Moves between">
        <button aria-pressed={!byZone} onclick={() => (byZone = false)}>Between areas</button>
        <button aria-pressed={byZone} onclick={() => (byZone = true)}>Between {zones.kind === 'run' ? `zones of run ${zones.run}${zones.rank > 1 ? `, number ${zones.rank}` : ''}` : 'zones of the study'}</button>
      </div>
    {/if}
    {#if busy}<p class="hint">Migration is worked out again when the search is done.</p>{:else if working}<p class="hint" role="status">Working out the indicators</p>{/if}
    {#if error}<p class="warning" role="alert">{error}</p>{/if}
  </section>

  {#if found}
    <section class="stack">
      <h2>On the map</h2>
      <label>
        <span>Colour {zoned ? 'zones' : 'areas'} by</span>
        <select bind:value={key}>{#each found.local as i (i.key)}<option value={i.key}>{i.name}</option>{/each}</select>
      </label>
      {#if shown && scale}
        <div class="key">
          {#each scale.classes as c (c.colour)}<span><i style:background={c.colour}></i>{api.show(c.from)} to {api.show(c.to)}</span>{/each}
          {#if shown.values.some((v) => v === null)}<span><i style:background={scale.none}></i>No data</span>{/if}
        </div>
        {#if unitText(shown.unit)}<p class="hint">Unit: {shown.unit}</p>{/if}
      {/if}
      <div class="row">
        <label class="check"><input type="checkbox" bind:checked={arrows} /><span>Show the largest flows</span></label>
        <input class="most" type="number" min="1" max="2000" bind:value={most} disabled={!arrows} aria-label="Number of flows" />
      </div>
      {#if arrows}
        <p class="hint">
          {#if selected === null}Click {zoned ? 'a zone' : 'an area'} for its own flows.
          {:else}<span class="way in"></span> to {name(selected)}, <span class="way out"></span> from {name(selected)}.{/if}
          {#if flows.length}The widest arrow is {api.show(flows[0][2])} movers.{/if}
        </p>
      {/if}
    </section>

    {#if selected !== null && selected < found.names.length}
      <section class="stack">
        <div class="row"><h2>{name(selected)}</h2><span class="space"></span><button class="link" onclick={() => onselect(null)}>Close</button></div>
        <table><tbody>{#each found.local as i (i.key)}<tr><th>{i.name}</th><td>{text(i.values[selected], i.unit)}</td></tr>{/each}</tbody></table>
      </section>
    {/if}

    <section class="stack">
      <h2>Whole map</h2>
      {#each groups as [title, keys] (title)}
        <table>
          <caption>{title}</caption>
          <tbody>{#each keys.map((k) => byKey.get(k)!) as i (i.key)}<tr><th>{i.name}</th><td>{text(i.value, i.unit)}</td></tr>{/each}</tbody>
        </table>
      {/each}
      {#if found.inside_areas < found.zone_of.length}
        <p class="hint">These flows give moves inside {api.show(found.inside_areas)} of {api.show(found.zone_of.length)} areas. {found.inside_areas || zoned ? 'Those inside the others are not counted.' : 'What needs them has no data.'}</p>
      {/if}
      <label><span>Fewest movers that connect two {zoned ? 'zones' : 'areas'}</span><input type="number" min="0.01" step="any" bind:value={least} /></label>
    </section>

    {#key found}<DistanceModel {found} {name} {zoned} busy={busy || working} file={set?.name ?? ''} {onmessage} />{/key}

    <section class="stack">
      <h2>Save</h2>
      <select bind:value={content} aria-label="What to save">
        <option value="system">Indicators of the whole map</option>
        <option value="places">Indicators of each {zoned ? 'zone' : 'area'}, as a map or table</option>
        <option value="long">Indicators of each {zoned ? 'zone' : 'area'}, a row for every value</option>
        <option value="shown">The flows drawn now, as lines or table</option>
        <option value="flows">All flows between {zoned ? 'zones' : 'areas'}</option>
      </select>
      <button onclick={write} disabled={busy || working}>Save as…</button>
      {#if removing}
        <p class="warning">Take the flows {set?.name} out of this project? {view.scales.some((s) => s.spec.flows === set?.name) ? 'Its comparisons of numbers of zones go too. ' : ''}The file they came from is not touched.</p>
        <div class="modes"><button onclick={() => (removing = false)}>Keep them</button><button onclick={remove} disabled={busy}>Remove them</button></div>
      {:else}
        <button class="link" onclick={() => (removing = true)}>Remove these flows</button>
      {/if}
    </section>
  {/if}

  {#if set}
    <ScaleEffects {view} {set} {population} {least} {busy} bind:comparing {contiguity} {onview} {onmessage} />
  {/if}
</div>

<style>
  .panel { overflow: auto; }
  section { padding: 14px 16px; border-bottom: 1px solid var(--line); }
  h2 { font-size: 15px; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; align-items: end; }
  .modes { display: flex; gap: 6px; }
  .modes button { flex: 1; padding-inline: 8px; }
  [aria-pressed='true'] { background: var(--selected); border-color: var(--accent); }
  .key { display: grid; gap: 4px; font-size: 12.5px; }
  .key span { display: flex; align-items: center; gap: 8px; font-variant-numeric: tabular-nums; }
  .key i { width: 22px; height: 12px; border-radius: 3px; border: 1px solid var(--line); }
  .most { width: 80px !important; margin-left: auto; }
  .space { flex: 1; }
  .way { display: inline-block; width: 18px; height: 4px; border-radius: 2px; vertical-align: middle; }
  .way.in { background: var(--link-island); }
  .way.out { background: var(--flow-out); }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  caption { text-align: left; color: var(--muted); font-size: 12.5px; padding-bottom: 2px; }
  th { text-align: left; font-weight: 400; padding: 3px 8px 3px 0; }
  td { text-align: right; white-space: nowrap; padding: 3px 0; font-variant-numeric: tabular-nums; }
  tr + tr { border-top: 1px solid var(--line); }
  button.link { justify-self: start; }
</style>
