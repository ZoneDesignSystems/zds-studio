<script lang="ts">
  import { SvelteMap, SvelteSet } from 'svelte/reactivity';
  import * as api from './api';

  /** `onchoose` gets what was ticked, in words and exactly. */
  let { tables, busy, onchoose }: { tables: api.CensusTable[]; busy: boolean; onchoose: (text: string, picked: api.Picked[]) => void } = $props();

  let find = $state('');
  let used = $state(false);
  /** Categories by dataset, once looked at. */
  const known = new SvelteMap<string, api.Categories[] | string>();
  /** What was ticked: dataset, dimension and name. */
  const ticked = new SvelteSet<string>();
  const key = (dataset: string, dimension: string, name: string) => JSON.stringify([dataset, dimension, name]);

  const shown = $derived(tables.filter((t) => t.name.toLowerCase().includes(find.trim().toLowerCase())));
  const inTable = (dataset: string) => [...ticked].filter((k) => JSON.parse(k)[0] === dataset).length;

  async function look(dataset: string) {
    if (Array.isArray(known.get(dataset))) return;
    known.set(dataset, 'Loading');
    try {
      known.set(dataset, await api.censusCategories(dataset));
    } catch (e) {
      known.set(dataset, String(e));
    }
  }

  function choose() {
    const all = [...ticked].map((k) => JSON.parse(k) as [string, string, string]);
    const picked = tables.map((t) => ({ ...t, categories: all.filter((k) => k[0] === t.dataset).map((k): [string, string] => [k[1], k[2]]) })).filter((t) => t.categories.length);
    used = true;
    onchoose(`Please get these census variables, each as its own field:\n${picked.map((t) => `- ${t.name}: ${t.categories.map((c) => `"${c[1]}"`).join(', ')}`).join('\n')}`,
      picked.map(({ dataset, categories }) => ({ dataset, categories })));
  }
</script>

{#snippet box(k: string, name: string)}
  <label class="check"><input type="checkbox" checked={ticked.has(k)} onchange={(e) => (e.currentTarget.checked ? ticked.add(k) : ticked.delete(k))} /><span>{name}</span></label>
{/snippet}

{#snippet topic(t: api.CensusTable, found: api.Categories[] | string | undefined, count: number)}
  <details ontoggle={(e) => { if (e.currentTarget.open) look(t.dataset); }}>
    <summary>{t.name}{count ? ` (${count})` : ''} <span class="hint">{t.counts}</span></summary>
    {#if Array.isArray(found)}
      {#each found as d (d.dimension)}
        {#if found.length > 1}<p class="hint">{d.about}</p>{/if}
        {#each d.names as name (name)}
          {@render box(key(t.dataset, d.dimension, name), name)}
        {/each}
      {/each}
      {#if !found.length}<p class="hint">A single number for each area. Ask for it by name.</p>{/if}
    {:else if found}<p class="hint">{found}</p>{/if}
  </details>
{/snippet}

<details class="census" open={!used}>
  <summary><strong>Census 2021 variables</strong> <span class="hint">{tables.length} topics</span></summary>
  <div class="stack">
    <input type="search" bind:value={find} placeholder="Find a topic, such as health" aria-label="Find a topic" />
    <div class="topics">
      {#each shown as t (t.dataset)}
        {@render topic(t, known.get(t.dataset), inTable(t.dataset))}
      {:else}<p class="hint">No topic has this in its name.</p>{/each}
    </div>
    <button class="primary" onclick={choose} disabled={!ticked.size || busy}>{ticked.size ? `Get ${ticked.size} ${ticked.size === 1 ? 'variable' : 'variables'}…` : 'Tick what you need'}</button>
  </div>
</details>

<style>
  .census { padding: 12px; border: 1px solid var(--accent); border-radius: 8px; }
  .census[open] > summary { margin-bottom: 10px; }
  summary { cursor: pointer; }
  .topics { max-height: 300px; overflow: auto; display: grid; gap: 6px; align-content: start; }
  .topics details[open] { padding-bottom: 6px; }
  .topics label { margin: 4px 0 0 16px; }
  .topics p { margin: 4px 0 0 16px; }
</style>
