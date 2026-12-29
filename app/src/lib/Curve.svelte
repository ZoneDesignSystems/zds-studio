<script lang="ts">
  import * as api from './api';

  let { exploration, zones, onpick }: {
    exploration: api.Exploration;
    zones: number | null;
    onpick: (zones: number) => void;
  } = $props();

  const W = 252, H = 150, LEFT = 8, RIGHT = 8, TOP = 22, BOTTOM = 20;
  const measure = $derived(exploration.range.measure);
  const model = $derived(exploration.suggested !== null);
  const points = $derived(
    exploration.curve.points.flatMap((p, i) => {
      const value = model ? p.evidence?.[measure] : p.score;
      return value === undefined ? [] : [{ ...p, value, smooth: exploration.suggested?.smooth[i] ?? value }];
    }),
  );
  const low = $derived(Math.min(...points.flatMap((p) => [p.value, p.smooth])));
  const high = $derived(Math.max(...points.flatMap((p) => [p.value, p.smooth])));
  const first = $derived(points[0].zones);
  const last = $derived(points[points.length - 1].zones);
  // Numbers tried are evenly spaced by ratio, so the axis is too.
  const x = (z: number) => LEFT + ((W - LEFT - RIGHT) * Math.log(z / first)) / Math.log(last / first);
  const y = (v: number) => TOP + ((H - TOP - BOTTOM) * (high - v)) / (high - low || 1);
  const line = $derived(points.map((p) => `${x(p.zones).toFixed(1)},${y(p.smooth).toFixed(1)}`).join(' '));
  const ticks = $derived(
    [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000, 50000].filter((t) => t >= first && t <= last),
  );

  let hover = $state<number | null>(null);
  const near = (z: number) => points.reduce((a, b) => (Math.abs(Math.log(b.zones / z)) < Math.abs(Math.log(a.zones / z)) ? b : a));
  const picked = $derived(points.find((p) => p.zones === zones));
  const shown = $derived(hover === null ? picked : points[hover]);
  /** Numbers that fit about as well as the best. */
  const good = $derived(exploration.suggested && exploration.suggested.from < exploration.suggested.to ? exploration.suggested : undefined);
  const best = $derived(points.find((p) => p.zones === api.startingNumber(exploration)));
  const name = $derived(model ? measure.toUpperCase() : 'Score');

  function under(e: PointerEvent | MouseEvent) {
    const box = (e.currentTarget as Element).getBoundingClientRect();
    const share = (((e.clientX - box.left) / box.width) * W - LEFT) / (W - LEFT - RIGHT);
    return points.indexOf(near(first * (last / first) ** Math.min(1, Math.max(0, share))));
  }

  function key(e: KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const at = points.indexOf(near(zones ?? first));
    onpick(points[Math.min(points.length - 1, Math.max(0, at + step))].zones);
  }
</script>

<figure>
  <figcaption>{name} by number of zones <span class="hint">lower is better</span></figcaption>
  <svg viewBox="0 0 {W} {H}" role="slider" tabindex="0" aria-label="Number of zones on the curve" aria-valuemin={first} aria-valuemax={last}
    aria-valuenow={zones ?? first} onpointermove={(e) => (hover = under(e))} onpointerleave={() => (hover = null)}
    onclick={(e) => onpick(points[under(e)].zones)} onkeydown={key}>
    <line class="axis" x1={LEFT} x2={W - RIGHT} y1={H - BOTTOM} y2={H - BOTTOM} />
    {#each ticks as t (t)}
      <text class="tick" x={x(t)} y={H - 6} text-anchor="middle">{t}</text>
    {/each}
    {#if good}
      <rect class="good" x={x(good.from)} width={x(good.to) - x(good.from)} y={TOP - 6} height={H - BOTTOM - TOP + 6} />
    {/if}
    {#if shown}<line class="cross" x1={x(shown.zones)} x2={x(shown.zones)} y1={TOP - 6} y2={H - BOTTOM} />{/if}
    <polyline points={line} />
    {#if model}{#each points as p (p.zones)}<circle class="tried" cx={x(p.zones)} cy={y(p.value)} r="1.5" />{/each}{/if}
    {#if best}
      <circle class="best" cx={x(best.zones)} cy={y(best.smooth)} r="5" />
    {/if}
    {#if shown}
      <circle class="shown" cx={x(shown.zones)} cy={y(shown.smooth)} r="4" />
      <text class="value" x={x(shown.zones)} y="11" text-anchor={x(shown.zones) < 70 ? 'start' : x(shown.zones) > W - 70 ? 'end' : 'middle'}>
        {shown.zones} {shown.zones === 1 ? 'zone' : 'zones'}: {model ? shown.value.toFixed(0) : api.showScore(shown.value)}
      </text>
    {/if}
  </svg>
  {#if model}<p class="hint">Dots are the numbers tried. The line smooths out luck{good ? ', and the band marks numbers that fit about as well' : ''}.</p>{/if}
  <details>
    <summary>Table</summary>
    <div class="table">
      <table>
        <thead><tr><th>Zones</th><th>{name}</th></tr></thead>
        <tbody>
          {#each points as p (p.zones)}
            <tr class={{ chosen: p.zones === zones }}><td><button class="link" onclick={() => onpick(p.zones)}>{p.zones}</button></td><td>{model ? p.value.toFixed(1) : api.showScore(p.value)}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  </details>
</figure>

<style>
  figure { margin: 0; display: grid; gap: 4px; }
  figcaption { font-size: 13px; font-weight: 600; }
  figcaption .hint { font-weight: 400; }
  p { margin: 0; }
  svg { width: 100%; height: auto; cursor: pointer; touch-action: none; }
  polyline { fill: none; stroke: var(--accent); stroke-width: 2; stroke-linejoin: round; }
  .good { fill: var(--accent); opacity: 0.15; }
  .tried { fill: var(--muted); }
  .axis { stroke: var(--field-line); }
  .cross { stroke: var(--muted); stroke-width: 1; }
  .best { fill: var(--panel); stroke: var(--accent); stroke-width: 2; }
  .shown { fill: var(--ink); stroke: var(--panel); stroke-width: 2; }
  text { fill: var(--ink); font-size: 11px; }
  .tick { fill: var(--muted); }
  summary { cursor: pointer; font-size: 12.5px; color: var(--accent); }
  .table { max-height: 180px; overflow: auto; }
  table { width: 100%; border-collapse: collapse; font-size: 12.5px; font-variant-numeric: tabular-nums; }
  th, td { padding: 2px 8px; text-align: right; }
  .chosen { background: var(--selected); }
</style>
