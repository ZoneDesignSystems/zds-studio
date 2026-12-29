<script lang="ts">
  import { save } from '$platform';
  import * as api from './api';

  let { found, name, zoned, busy, file, onmessage }: {
    found: api.Migration;
    name: (place: number) => string;
    /** Whether places are zones, not areas. */
    zoned: boolean;
    busy: boolean;
    /** Name of the flows, for file names. */
    file: string;
    onmessage: (text: string) => void;
  } = $props();

  let decay = $state<api.ModelSpec['decay']>('power');
  let inside = $state(false);
  let likely = $state(false);
  let model = $state.raw<api.DistanceModel | null>(null);
  let error = $state('');
  let working = $state(false);

  const digits = (v: number) => v.toLocaleString('en-GB', { maximumSignificantDigits: 5 });

  async function fit() {
    working = true;
    error = '';
    model = null;
    try {
      model = await api.distanceModel({ decay, inside, likely: likely && decay === 'power' });
    } catch (e) {
      error = String(e);
    }
    working = false;
  }

  async function write(pairs: boolean) {
    const path = await save({ title: 'Save', defaultPath: `model_${file.replace(/[\\/:*?"<>|]/g, '_')}${pairs ? '_pairs' : ''}.csv`, filters: [{ name: 'CSV table', extensions: ['csv'] }] });
    if (!path) return;
    try {
      await api.saveDistanceModel(pairs, path);
      onmessage(`Saved ${api.fileName(path)}.`);
    } catch (e) {
      error = String(e);
    }
  }
</script>

{#snippet gaps(title: string, rows: api.Flow[])}
  <table>
    <caption>{title}</caption>
    <tbody>{#each rows as [from, to, movers, modelled] (from + '-' + to)}<tr><th>{from === to ? `Inside ${name(from)}` : `${name(from)} to ${name(to)}`}</th><td>{api.show(Math.round(movers))}, model {api.show(Math.round(modelled))}</td></tr>{/each}</tbody>
  </table>
{/snippet}

<section class="stack">
  <h2>Distance model</h2>
  <p class="hint">How strongly movement falls with distance, given how many people leave and reach each {zoned ? 'zone' : 'area'}. The method is that of ASPIC by Prof John Stillwell.</p>
  <label>
    <span>Movement falls</span>
    <select bind:value={decay} onchange={() => (model = null)}>
      <option value="power">with a power of distance</option>
      <option value="exponential">exponentially with distance</option>
    </select>
  </label>
  {#if decay === 'power'}
    <label>
      <span>Choose beta</span>
      <select bind:value={likely} onchange={() => (model = null)}>
        <option value={false}>by mean distance, as ASPIC</option>
        <option value={true}>most likely, by mean logarithm</option>
      </select>
    </label>
  {/if}
  <label class="check"><input type="checkbox" bind:checked={inside} onchange={() => (model = null)} /><span>Model moves inside {zoned ? 'zones' : 'areas'} too</span></label>
  {#if inside && found.inside_areas < found.zone_of.length}
    <p class="hint">The flows give moves inside only {api.show(found.inside_areas)} of {api.show(found.zone_of.length)} areas, so the model lacks the others.</p>
  {/if}
  {#if working}
    <button onclick={() => api.cancel()}>Stop fitting</button>
  {:else}
    <button onclick={fit} disabled={busy}>Fit the model</button>
  {/if}
  {#if error}<p class="warning" role="alert">{error}</p>{/if}
  {#if model}
    <table>
      <tbody>
        <tr><th>Distance decay (beta)</th><td>{digits(model.beta)}{model.spec.decay === 'exponential' ? ` per ${model.distance_unit}` : ''}</td></tr>
        <tr><th>R²</th><td>{model.r_squared.toFixed(3)}</td></tr>
        <tr><th>Movers the model misplaces</th><td>{model.dissimilarity.toFixed(1)}%</td></tr>
        {#if model.spec.likely}<tr><th>Mean distance in the model</th><td>{digits(model.predicted_distance)} {model.distance_unit}</td></tr>{/if}
        <tr><th>Mean distance moved</th><td>{digits(model.observed_distance)} {model.distance_unit}</td></tr>
      </tbody>
    </table>
    {@render gaps('More movers than the model expects', model.more)}
    {@render gaps('Fewer movers than the model expects', model.fewer)}
    <div class="row">
      <button onclick={() => write(false)}>Save model…</button>
      <button onclick={() => write(true)} title="Movers, model and distance for every pair">Save all pairs…</button>
    </div>
  {/if}
</section>

<style>
  section { padding: 14px 16px; border-bottom: 1px solid var(--line); }
  h2 { font-size: 15px; }
  table { width: 100%; border-collapse: collapse; font-size: 13px; }
  caption { text-align: left; color: var(--muted); font-size: 12.5px; padding-bottom: 2px; }
  th { text-align: left; font-weight: 400; padding: 3px 8px 3px 0; }
  td { text-align: right; padding: 3px 0; font-variant-numeric: tabular-nums; white-space: nowrap; }
  tr + tr { border-top: 1px solid var(--line); }
  .row button { flex: 1; padding-inline: 8px; }
</style>
