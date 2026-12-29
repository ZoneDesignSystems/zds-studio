<script lang="ts">
  import * as api from './api';
  import { blank, equalise, reweigh, type Draft } from './criteria';

  let { criteria = $bindable(), fields, flows, areas }: { criteria: Draft[]; fields: api.Field[]; flows: api.FlowSet[]; areas: number } = $props();

  const every: { value: api.Aim['aim']; label: string; help: string }[] = [
    { value: 'equal-totals', label: 'Equal totals', help: 'Zones with the same total, such as population.' },
    { value: 'similar-values', label: 'Similar values inside', help: 'Areas within a zone are alike. Divide counts by a population first, or areas will match on size alone.' },
    { value: 'similar-rates', label: 'Similar rates inside', help: 'For counts of cases, such as deaths. Allows for chance in small numbers.' },
    { value: 'moves-inside', label: 'Moves kept inside', help: 'People who move mostly stay in the zone, as in travel-to-work areas.' },
  ];
  // Without flows there is nothing to keep, unless an earlier design is shown.
  const aims = $derived(every.filter((a) => a.value !== 'moves-inside' || flows.length || criteria.some((c) => c.aim === a.value)));

  const numeric = $derived(fields.filter((f) => f.not_numeric < areas));
  const weights = $derived(criteria.map((c) => c.weight));
  const equal = $derived(weights.every((w) => Math.abs(w - weights[0]) < 1e-6));

  const setWeights = (next: number[]) => next.forEach((w, i) => (criteria[i].weight = w));

  function add() {
    // Another of the same kind is the likeliest wish.
    const n = criteria.length;
    criteria.forEach((c) => (c.weight *= n / (n + 1)));
    criteria.push({ ...blank(), aim: criteria[n - 1].aim, weight: 100 / (n + 1) });
  }

  function remove(i: number) {
    criteria.splice(i, 1);
    const left = criteria.reduce((sum, c) => sum + c.weight, 0);
    setWeights(left > 0 ? criteria.map((c) => (100 * c.weight) / left) : equalise(criteria.length));
  }
</script>

{#snippet fieldChoice(label: string, value: string, set: (v: string) => void, none?: string)}
  <label>
    <span>{label}</span>
    <select {value} onchange={(e) => set(e.currentTarget.value)}>
      <option value="" disabled={!none}>{none ?? 'Choose a field'}</option>
      {#each numeric as f (f.name)}
        <option value={f.name} disabled={f.not_numeric > 0}>{f.name}{f.not_numeric ? ` (${api.show(f.not_numeric)} missing)` : ''}</option>
      {/each}
    </select>
  </label>
{/snippet}

{#each criteria as c, i (c.key)}
  <div class="card stack" role="group" aria-label="Criterion {i + 1}">
    {#if criteria.length > 1}
      <div class="row head">
        <strong>Criterion {i + 1}</strong>
        <button class="link" onclick={() => remove(i)} aria-label="Remove criterion {i + 1}">Remove</button>
      </div>
    {/if}
    <label>
      <span>Zones should have</span>
      <select bind:value={c.aim}>{#each aims as a (a.value)}<option value={a.value}>{a.label}</option>{/each}</select>
      <span class="hint" style="font-weight: 400">{aims.find((a) => a.value === c.aim)?.help}</span>
    </label>
    {#if c.aim === 'similar-rates'}
      {@render fieldChoice('Cases', c.cases, (v) => (c.cases = v))}
      {@render fieldChoice('Population', c.population, (v) => (c.population = v))}
      <label class="check"><input type="checkbox" bind:checked={c.chi_square} /><span>Judge by chi-square instead of deviance</span></label>
    {:else if c.aim === 'moves-inside'}
      <label>
        <span>Flows</span>
        <select bind:value={c.flows}>
          <option value="" disabled>Choose flows</option>
          {#each flows as f (f.id)}<option>{f.name}</option>{/each}
        </select>
      </label>
      <label class="check"><input type="checkbox" bind:checked={c.beyond_chance} /><span>Count only what exceeds chance</span></label>
      <p class="hint">{c.beyond_chance ? 'Large zones keep many moves whatever their borders, so that share is taken off.' : 'One zone tends to take nearly everything. Add a criterion for equal totals to prevent that.'}</p>
    {:else}
      {@render fieldChoice('Field', c.field, (v) => (c.field = v))}
      {#if c.aim === 'equal-totals'}
        <label class="check"><input type="checkbox" bind:checked={c.squared} /><span>Count large gaps for more</span></label>
      {:else}
        {@render fieldChoice('Divide by', c.per, (v) => (c.per = v), 'Nothing')}
        <label class="check"><input type="checkbox" bind:checked={c.log} /><span>Use logarithms</span></label>
      {/if}
    {/if}
    {#if criteria.length > 1}
      <div class="row weight">
        <span id="weight-{c.key}">Weight</span>
        <input type="range" min="0" max="100" step="1" aria-labelledby="weight-{c.key}" value={c.weight}
          oninput={(e) => setWeights(reweigh(weights, i, Number(e.currentTarget.value)))} />
        <output>{c.weight.toFixed(1).replace('.0', '')}%</output>
      </div>
    {/if}
  </div>
{/each}
<div class="row">
  <button onclick={add}>Add criterion</button>
  {#if criteria.length > 1}<button title="All goals then matter equally, each measured by how much it can gain" onclick={() => setWeights(equalise(criteria.length))} disabled={equal}>Equal weights</button>{/if}
</div>

<style>
  .card { padding: 12px; border: 1px solid var(--line); border-radius: 6px; }
  .head { justify-content: space-between; }
  .link { padding: 0; border: 0; background: none; color: var(--accent); }
  .weight { font-size: 13px; font-weight: 600; flex-wrap: nowrap; }
  .weight input { flex: 1; min-width: 0; }
  output { width: 48px; text-align: right; font-variant-numeric: tabular-nums; }
</style>
