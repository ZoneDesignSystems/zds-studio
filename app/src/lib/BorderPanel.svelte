<script lang="ts">
  import { save } from '$platform';
  import * as api from './api';

  let { of, zoning, busy, onborders, onmessage }: {
    /** The run or study whose good zonings count. */
    of: { run: number } | { study: number };
    /** The zoning on the map. */
    zoning: api.Zoning | undefined;
    busy: boolean;
    onborders: (borders: api.Borders | undefined) => void;
    onmessage: (text: string) => void;
  } = $props();

  let on = $state(false);
  let percent = $state(5);
  /** The percentage while the slider moves. */
  let sliding = $state(5);
  let effort = $state(1);
  let found = $state.raw<api.Borders | null>();
  let working = $state(false);
  const key = $derived('run' in of ? `run ${of.run}` : `study ${of.study}`);

  // Longer walks were asked for one run and percentage only.
  $effect.pre(() => {
    void [key, percent];
    effort = 1;
  });

  $effect(() => {
    const [kind, id] = key.split(' ');
    if (!on || busy) {
      found = undefined;
      onborders(undefined);
      return;
    }
    const wanted = { [kind]: Number(id), percent, effort };
    let stale = false;
    working = true;
    api.borders(wanted).then(
      (answer) => {
        if (stale) return;
        found = answer;
        working = false;
        onborders(answer ?? undefined);
      },
      (e) => {
        if (stale) return;
        working = false;
        onmessage(String(e));
      },
    );
    return () => {
      stale = true;
      // Only the estimate for the old choice can be running.
      if (working) api.cancel();
      working = false;
      onborders(undefined);
    };
  });

  /** How the borders of the zoning on the map do. */
  const own = $derived.by(() => {
    if (!found || !zoning) return undefined;
    const shares = found.borders.filter(({ areas: [a, b] }) => zoning.zone_of[a] !== zoning.zone_of[b]).map((b) => b.share);
    return { all: shares.length, firm: shares.filter((s) => s >= 0.9).length, weak: shares.filter((s) => s < 0.5).length };
  });
  const points = $derived(found?.doubt == null ? '' : (100 * found.doubt).toLocaleString('en-GB', { maximumFractionDigits: found.doubt < 0.01 ? 1 : 0 }));

  async function saveBorders() {
    const path = await save({
      title: 'Save borders', defaultPath: `borders_${key.replace(' ', '_')}.geojson`,
      filters: [{ name: 'Lines for a map', extensions: ['geojson'] }, { name: 'CSV table', extensions: ['csv'] }],
    });
    if (!path) return;
    try {
      await api.saveBorders(path);
      onmessage(`Saved ${api.fileName(path)}.`);
    } catch (e) {
      onmessage(String(e));
    }
  }
</script>

<div class="borders stack">
  <label class="check"><input type="checkbox" bind:checked={on} disabled={busy} /><span>Show how certain borders are</span></label>
  {#if on && !busy}
    <label>
      <span>Good zonings: up to {sliding}% worse than the best</span>
      <input type="range" min="1" max="20" step="1" bind:value={sliding} onchange={() => (percent = sliding)} />
    </label>
    {#if working}
      <p class="hint" role="status">Looking through good zonings</p>
    {:else if found === null}
      <p class="hint">This study has no figures for borders, because it did not visit every zoning or was made by an earlier version. A run can estimate them.</p>
    {:else if found}
      <div class="key"><i class="weak"></i>Rarely a border<i class="firm"></i>Always a border</div>
      <p class="hint">
        {#if found.zonings !== null}{found.zonings === 1 ? 'Only the best zoning is this good.' : `Counted over all ${api.show(found.zonings)} good zonings.`}
        {:else}Estimated. Shares may be off by {points} percentage {points === '1' ? 'point' : 'points'} or more.{found.starts === 1 ? ' Only one start was this good, so more starts would help.' : ''}{/if}
      </p>
      {#if (found.doubt ?? 0) > 0.05}<p class="warning">This is a rough picture, and borders probably look more certain than they are. Looking for longer makes it better.</p>{/if}
      {#if own}<p>Of the {api.show(own.all)} borders between areas in this zoning, {api.show(own.firm)} are in at least 90% of good zonings and {api.show(own.weak)} in fewer than half.</p>{/if}
      <div class="row">
        {#if found.zonings === null}<button onclick={() => (effort *= 4)} title="Takes four times as long">Look for longer</button>{/if}
        <button onclick={saveBorders}>Save borders…</button>
      </div>
    {/if}
  {/if}
</div>

<style>
  p { margin: 0; }
  .key { display: flex; align-items: center; gap: 6px; font-size: 12.5px; }
  .key i { width: 26px; border-radius: 3px; }
  .key .weak { height: 1px; background: var(--border-weak); }
  .key .firm { height: 5px; margin-left: 12px; background: var(--border-firm); }
</style>
