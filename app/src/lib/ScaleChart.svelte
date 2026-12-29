<script lang="ts">
  import * as api from './api';

  let { indicator }: { indicator: api.ScaleIndicator } = $props();

  const W = 300, H = 170, LEFT = 46, RIGHT = 8, TOP = 8, BOTTOM = 32;
  const points = $derived(indicator.spreads.flatMap((s) => (s.mean === null ? [] : [{ ...s, mean: s.mean, least: s.least!, most: s.most!, low: s.percentiles[1]!, high: s.percentiles[3]! }])));
  const first = $derived(points[0].zones);
  const last = $derived(points[points.length - 1].zones);
  const ends = $derived([...points.flatMap((p) => [p.least, p.most]), ...(indicator.areas === null ? [] : [indicator.areas])]);
  const bottom = $derived(Math.min(...ends));
  const top = $derived(Math.max(...ends));
  // By ratio, since intensity then follows a straight line.
  const x = (z: number) => LEFT + ((W - LEFT - RIGHT) * Math.log(z / first)) / (Math.log(last / first) || 1);
  const y = (v: number) => TOP + ((H - TOP - BOTTOM) * (top - v)) / (top - bottom || 1);
  const at = (z: number, v: number) => `${x(z).toFixed(1)},${y(v).toFixed(1)}`;
  const band = (low: 'least' | 'low', high: 'most' | 'high') => [...points.map((p) => at(p.zones, p[high])), ...points.toReversed().map((p) => at(p.zones, p[low]))].join(' ');
  const ticks = $derived([2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 20000].filter((t) => t >= first && t <= last));

  let read = $state<number | null>(null);
  const shown = $derived(points[Math.min(read ?? points.length - 1, points.length - 1)]);
  const near = (z: number) => points.reduce((a, p, i) => (Math.abs(Math.log(p.zones / z)) < Math.abs(Math.log(points[a].zones / z)) ? i : a), 0);

  function under(e: PointerEvent) {
    const box = (e.currentTarget as Element).getBoundingClientRect();
    const share = (((e.clientX - box.left) / box.width) * W - LEFT) / (W - LEFT - RIGHT);
    return near(first * (last / first) ** Math.min(1, Math.max(0, share)));
  }

  function key(e: KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    read = Math.min(points.length - 1, Math.max(0, (read ?? points.length - 1) + step));
  }
</script>

<figure>
  <figcaption>
    <strong>{shown.zones} zones: mean {api.showScore(shown.mean)}</strong><br />
    Middle half {api.showScore(shown.low)} to {api.showScore(shown.high)}, all {api.showScore(shown.least)} to {api.showScore(shown.most)}
  </figcaption>
  {#if points.length > 1}
    <svg viewBox="0 0 {W} {H}" role="slider" tabindex="0" aria-label="{indicator.name} by number of zones" aria-valuemin={first} aria-valuemax={last} aria-valuenow={shown.zones}
      aria-valuetext="{shown.zones} zones: mean {api.showScore(shown.mean)}" onpointermove={(e) => (read = under(e))} onkeydown={key}>
      <text x={LEFT - 5} y={TOP + 8} text-anchor="end">{api.showScore(top)}</text>
      <text x={LEFT - 5} y={H - BOTTOM} text-anchor="end">{api.showScore(bottom)}</text>
      <polygon class="all" points={band('least', 'most')} />
      <polygon class="half" points={band('low', 'high')} />
      {#if indicator.areas !== null}<line class="areas" x1={LEFT} x2={W - RIGHT} y1={y(indicator.areas)} y2={y(indicator.areas)} />{/if}
      <line class="axis" x1={LEFT} x2={W - RIGHT} y1={H - BOTTOM + 2} y2={H - BOTTOM + 2} />
      {#each ticks as t (t)}<text x={x(t)} y={H - BOTTOM + 15} text-anchor="middle">{t}</text>{/each}
      <text x={(LEFT + W - RIGHT) / 2} y={H - 3} text-anchor="middle">Number of zones, by ratio</text>
      <line class="cross" x1={x(shown.zones)} x2={x(shown.zones)} y1={TOP} y2={H - BOTTOM} />
      <polyline points={points.map((p) => at(p.zones, p.mean)).join(' ')} />
      <circle cx={x(shown.zones)} cy={y(shown.mean)} r="4" />
    </svg>
    <p class="hint">Line: mean. Dark band: middle half of the zonings. Light band: all of them.{#if indicator.areas !== null}{' '}Dashed: the areas themselves, {api.showScore(indicator.areas)}.{/if}</p>
  {/if}
</figure>

<style>
  figure { margin: 0; display: grid; gap: 4px; }
  figcaption { font-size: 12.5px; font-variant-numeric: tabular-nums; }
  svg { width: 100%; height: auto; touch-action: none; }
  .all, .half { fill: var(--accent); }
  .all { opacity: 0.18; }
  .half { opacity: 0.35; }
  polyline { fill: none; stroke: var(--accent); stroke-width: 2; stroke-linejoin: round; }
  .areas { stroke: var(--ink); stroke-width: 1.5; stroke-dasharray: 3 3; }
  .axis { stroke: var(--field-line); }
  .cross { stroke: var(--muted); }
  circle { fill: var(--ink); stroke: var(--panel); stroke-width: 2; }
  text { fill: var(--muted); font-size: 11px; }
</style>
