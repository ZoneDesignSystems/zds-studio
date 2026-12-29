<script lang="ts">
  import { save } from '$platform';
  import * as api from './api';
  import BorderPanel from './BorderPanel.svelte';

  let { view, studyId, kept, zoning, busy, onstudy, onkept, onreuse, onborders, onmessage }: {
    view: api.View;
    studyId: number;
    /** Which of the zonings kept is on the map: `best`, `lowest pearson` and so on. */
    kept: string;
    zoning: api.Zoning | undefined;
    /** Whether a design or study is running. */
    busy: boolean;
    onborders: (borders: api.Borders | undefined) => void;
    onstudy: (id: number) => void;
    onkept: (kept: string) => void;
    onreuse: (study: api.Study) => void;
    onmessage: (text: string) => void;
  } = $props();

  const study = $derived(view.studies.find((s) => s.id === studyId)!);
  const found = $derived(study.findings);
  const label = (v: api.Variable | null) => (v ? (v.per ? `${v.field} per ${v.per}` : v.field) : '');
  const names = $derived<Record<string, [string, string]>>({
    score: ['Score', 'Lower is better.'],
    border_length: ['Border between zones', 'In map units.'],
    pearson: ['Pearson correlation', `Between ${label(study.question.x)} and ${label(study.question.y)}, over the zones.`],
    spearman: ['Spearman correlation', 'As Pearson, but of ranks, so a few extreme zones matter less.'],
    slope: ['Regression slope', `Change in ${label(study.question.y)} for each 1 more of ${label(study.question.x)}.`],
    r_squared: ['Regression R²', 'Share of the variation that the regression explains.'],
    pearson_weighted: [`Pearson, weighted by ${study.question.size}`, `As Pearson, but zones count by their ${study.question.size}.`],
    slope_weighted: [`Slope, weighted by ${study.question.size}`, `As the slope, but zones count by their ${study.question.size}.`],
    between_share_x: [`Between zones: ${label(study.question.x)}`, 'Share of the variance of the areas that lies between zones.'],
    between_share_y: [`Between zones: ${label(study.question.y)}`, 'Share of the variance of the areas that lies between zones.'],
    intraclass_x: [`Intraclass: ${label(study.question.x)}`, 'Intraclass correlation: how alike areas in the same zone are.'],
    intraclass_y: [`Intraclass: ${label(study.question.y)}`, 'Intraclass correlation: how alike areas in the same zone are.'],
    size_variation: ['Variation in size', `Coefficient of variation of ${study.question.size}: 0 means equal zones.`],
  });
  const spreads = $derived(found.spreads.filter((s) => s.statistic in names));

  let wanted = $state('pearson');
  const spread = $derived(spreads.find((s) => s.statistic === wanted) ?? spreads[0]);
  const choose = (statistic: string) => {
    wanted = statistic;
    // The map keeps its place: the lowest or highest, now of this statistic.
    if (kept !== 'best') onkept(`${kept.split(' ')[0]} ${statistic}`);
  };
  /** Value of the zoning on the map. */
  const shown = $derived(!spread ? undefined : kept === 'best' ? study.best[spread.statistic] : kept === `lowest ${spread.statistic}` ? spread.least : kept === `highest ${spread.statistic}` ? spread.most : undefined);

  const gap = $derived(found.search / found.best - 1);
  const verdict = $derived(
    gap < 1e-9 ? (found.proven ? 'The usual search found it too.' : 'It is also what the usual search found.')
      : `The usual search found one ${(100 * gap).toFixed(gap < 0.001 ? 3 : 1)}% worse.`,
  );

  const W = 300, H = 130, TOP = 16, BOTTOM = 20;
  // Room for all three marks, also when the areas lie outside the zonings.
  const low = $derived(spread ? Math.min(spread.least, spread.areas ?? spread.least) : 0);
  const high = $derived(spread ? Math.max(spread.most, spread.areas ?? spread.most) : 1);
  const px = (v: number) => 6 + ((W - 12) * (v - low)) / (high - low || 1);
  const tallest = $derived(Math.max(...(spread?.bins ?? [1])));
  const tall = (n: number) => ((H - TOP - BOTTOM) * n) / tallest;
  let hover = $state<number | null>(null);
  const edge = (i: number) => spread!.least + ((spread!.most - spread!.least) * i) / spread!.bins.length;
  const share = (n: number) => `${((100 * n) / spread!.defined).toLocaleString('en-GB', { maximumSignificantDigits: 2 })}%`;

  // The same statistic in the studies made together, for other numbers of zones.
  const scales = $derived(
    study.series === null ? [] : view.studies.filter((s) => s.series === study.series).flatMap((s) => {
      const own = s.findings.spreads.find((p) => p.statistic === spread?.statistic);
      return own ? [{ id: s.id, zones: s.spec.zones, own }] : [];
    }),
  );
  const ends = $derived(scales.flatMap(({ own }) => [own.percentiles[0], own.percentiles[4], ...(own.areas === null ? [] : [own.areas])]));
  const bottom = $derived(Math.min(...ends)), top = $derived(Math.max(...ends));
  const py = (v: number) => 8 + ((H - BOTTOM - 16) * (top - v)) / (top - bottom || 1);
  const column = $derived((W - 50) / Math.max(scales.length, 1));
  const cx = (i: number) => 50 + column * (i + 0.5);
  let scale = $state<number | null>(null);
  const read = $derived(scales.find((s) => s.id === (scale ?? studyId)));

  async function saveTable() {
    const path = await save({ title: 'Save statistics', defaultPath: `study_${study.id}.csv`, filters: [{ name: 'CSV table', extensions: ['csv'] }] });
    if (!path) return;
    try {
      await api.exportStudy(study.id, path);
      onmessage(`Saved ${api.fileName(path)}.`);
    } catch (e) {
      onmessage(String(e));
    }
  }
</script>

<div class="study stack">
  <label>
    <span>Study</span>
    <select value={studyId} onchange={(e) => onstudy(Number(e.currentTarget.value))}>
      {#each view.studies.toReversed() as s (s.id)}
        <option value={s.id}>{s.id}. {s.scenario}, {s.spec.zones} zones, {new Date(s.created_at).toLocaleString('en-GB', { dateStyle: 'short', timeStyle: 'short' })}</option>
      {/each}
    </select>
  </label>
  <p>
    {#if found.count === null}This map is too wide to count its zonings.
    {:else}<strong>{api.showCount(found.count)}</strong> possible zonings with {study.spec.zones} zones{study.spec.fewest > 1 ? ` of at least ${study.spec.fewest} areas` : ''}.
      {found.complete ? 'All were visited.' : `Figures come from a fair random sample of ${api.show(found.studied)}.`}{/if}
    {found.proven ? 'The best is proven.' : 'The best found is not proven to be the best.'}
    {verdict}
  </p>

  {#if spread}
    <label>
      <span>Statistic</span>
      <select value={spread.statistic} onchange={(e) => choose(e.currentTarget.value)}>
        {#each spreads as s (s.statistic)}<option value={s.statistic}>{names[s.statistic][0]}</option>{/each}
      </select>
      <span class="hint" style="font-weight: 400">{names[spread.statistic][1]}</span>
    </label>
    <figure>
      <figcaption>
        {#if hover !== null}{api.showScore(edge(hover))} to {api.showScore(edge(hover + 1))}: {share(spread.bins[hover])} of zonings
        {:else}Middle 90% of zonings: {api.showScore(spread.percentiles[0])} to {api.showScore(spread.percentiles[4])}{/if}
      </figcaption>
      <svg viewBox="0 0 {W} {H}" role="img" aria-label="{names[spread.statistic][0]} over the zonings, from {api.showScore(spread.least)} to {api.showScore(spread.most)}">
        {#each spread.bins as n, i (i)}
          <rect class="bar" x={px(edge(i)) + 0.5} width={Math.max(1, px(edge(i + 1)) - px(edge(i)) - 1)} y={H - BOTTOM - tall(n)} height={tall(n)} />
          <rect class="reach" role="presentation" x={px(edge(i))} width={Math.max(1, px(edge(i + 1)) - px(edge(i)))} y={TOP} height={H - TOP - BOTTOM}
            onpointerenter={() => (hover = i)} onpointerleave={() => (hover = null)} />
        {/each}
        <line class="axis" x1="6" x2={W - 6} y1={H - BOTTOM} y2={H - BOTTOM} />
        <text x="6" y={H - 6}>{api.showScore(low)}</text>
        <text x={W - 6} y={H - 6} text-anchor="end">{api.showScore(high)}</text>
        {#if spread.areas !== null}<line class="areas" x1={px(spread.areas)} x2={px(spread.areas)} y1={TOP - 8} y2={H - BOTTOM} />{/if}
        {#if shown !== undefined}<line class="shown" x1={px(shown)} x2={px(shown)} y1={TOP - 8} y2={H - BOTTOM} />{/if}
      </svg>
      <p class="hint">
        {#if shown !== undefined}<i class="shown"></i> Zoning on the map: {api.showScore(shown)}{/if}
        {#if spread.areas !== null}<br /><i class="areas"></i> The areas themselves: {api.showScore(spread.areas)}{/if}
      </p>
    </figure>
    {#if scales.length > 1}
      <figure>
        <figcaption>
          <strong>By number of zones</strong><br />
          {#if read}{read.zones} zones: median {api.showScore(read.own.percentiles[2])}, middle 90% {api.showScore(read.own.percentiles[0])} to {api.showScore(read.own.percentiles[4])}{/if}
        </figcaption>
        <svg viewBox="0 0 {W} {H}" role="group" aria-label="{names[spread.statistic][0]} by number of zones">
          <text x="44" y="12" text-anchor="end">{api.showScore(top)}</text>
          <text x="44" y={H - BOTTOM - 4} text-anchor="end">{api.showScore(bottom)}</text>
          {#if spread.areas !== null}<line class="areas" x1="50" x2={W} y1={py(spread.areas)} y2={py(spread.areas)} />{/if}
          {#each scales as s, i (s.id)}
            <line class={['span', s.id === studyId && 'own']} x1={cx(i)} x2={cx(i)} y1={py(s.own.percentiles[4])} y2={py(s.own.percentiles[0])} />
            <line class={['half', s.id === studyId && 'own']} x1={cx(i)} x2={cx(i)} y1={py(s.own.percentiles[3])} y2={py(s.own.percentiles[1])} />
            <circle cx={cx(i)} cy={py(s.own.percentiles[2])} r="3" />
            {#if scales.length <= 14 || i % 5 === 0}<text x={cx(i)} y={H - 6} text-anchor="middle">{s.zones}</text>{/if}
            <rect class="reach pick" role="button" tabindex="0" aria-label="Show {s.zones} zones" aria-pressed={s.id === studyId} x={cx(i) - column / 2} width={column} y="0" height={H}
              onclick={() => onstudy(s.id)} onkeydown={(e) => ['Enter', ' '].includes(e.key) && (e.preventDefault(), onstudy(s.id))}
              onpointerenter={() => (scale = s.id)} onpointerleave={() => (scale = null)} />
          {/each}
        </svg>
        <p class="hint">Dot: median. Thick line: middle 50% of zonings. Thin line: middle 90%.{#if spread.areas !== null}{' '}Dashed: the areas themselves.{/if} Click a number of zones to show it.</p>
      </figure>
    {/if}
    {#if study.others}<label>
      <span>Show on the map</span>
      <select value={kept} onchange={(e) => onkept(e.currentTarget.value)}>
        <option value="best">The best zoning</option>
        <option value={`lowest ${spread.statistic}`}>Lowest: {names[spread.statistic][0]}</option>
        <option value={`highest ${spread.statistic}`}>Highest: {names[spread.statistic][0]}</option>
      </select>
      {#if !found.complete}<span class="hint" style="font-weight: 400">Lowest and highest are those of the sample.</span>{/if}
    </label>{/if}
    <details>
      <summary>All statistics</summary>
      <div class="table">
        <table>
          <thead><tr><th>Statistic</th><th>5%</th><th>Median</th><th>95%</th><th>Best</th><th>Areas</th></tr></thead>
          <tbody>
            {#each spreads as s (s.statistic)}
              <tr><td>{names[s.statistic][0]}</td>{#each [s.percentiles[0], s.percentiles[2], s.percentiles[4], study.best[s.statistic], s.areas] as v, i (i)}<td class="number">{v === null || v === undefined ? '' : api.showScore(v)}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      </div>
    </details>
  {/if}
  <BorderPanel of={{ study: studyId }} {zoning} {busy} {onborders} {onmessage} />
  {#if zoning}
    <details>
      <summary>Zones on the map</summary>
      <div class="table">
        <table>
          <thead><tr><th>Zone</th>{#each zoning.headings as h, i (i)}<th class="number">{h}</th>{/each}</tr></thead>
          <tbody>{#each zoning.rows as row, z (z)}<tr><td>{z + 1}</td>{#each row as v, i (i)}<td class="number">{api.show(v)}</td>{/each}</tr>{/each}</tbody>
        </table>
      </div>
    </details>
  {/if}
  <div class="row">
    <button onclick={saveTable}>Save statistics…</button>
    <button onclick={() => onreuse(study)}>Use these settings</button>
  </div>
</div>

<style>
  .study { padding: 16px; overflow: auto; grid-template-columns: minmax(0, 1fr); }
  p { margin: 0; }
  figure { margin: 0; display: grid; gap: 4px; }
  figcaption { font-size: 12.5px; font-variant-numeric: tabular-nums; }
  svg { width: 100%; height: auto; }
  .bar { fill: var(--accent); opacity: 0.75; }
  .reach { fill: transparent; }
  .reach:hover { fill: var(--ink); opacity: 0.12; }
  .pick { cursor: pointer; }
  .span, .half { stroke: var(--accent); }
  .span { stroke-width: 2; }
  .half { stroke-width: 7; opacity: 0.6; }
  .half.own { opacity: 1; }
  circle { fill: var(--panel); stroke: var(--ink); stroke-width: 1.5; }
  .axis { stroke: var(--field-line); }
  line.shown { stroke: var(--ink); stroke-width: 2; }
  line.areas { stroke: var(--ink); stroke-width: 2; stroke-dasharray: 3 3; }
  i { display: inline-block; width: 14px; height: 0; margin-right: 4px; vertical-align: middle; border-top: 2px solid var(--ink); }
  i.areas { border-top-style: dashed; }
  text { fill: var(--muted); font-size: 11px; }
  summary { cursor: pointer; font-size: 12.5px; color: var(--accent); }
  .table { max-height: 260px; overflow: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 12px; font-variant-numeric: tabular-nums; }
  th, td { padding: 3px 6px; text-align: left; }
  .number, thead th:not(:first-child) { text-align: right; }
</style>
