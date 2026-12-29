<script lang="ts">
  import * as maplibre from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url';
  import { onMount } from 'svelte';
  import type { FeatureCollection } from 'geojson';
  import type { Borders, Flow, Link, MapData, Zoning } from './api';
  import { show } from './api';
  import type { LinkEditor } from './links';
  import { arrowHead, flowLines, type Overlay } from './migration';
  import { palette } from './palette';
  import { theme } from './theme.svelte';

  let {
    data, zoning, borders, editor, overlay, selected, streets, onselect, onstreetsfailed,
  }: {
    data: MapData;
    zoning: Zoning | undefined;
    /** How certain borders are, if that is wanted. */
    borders: Borders | undefined;
    /** Set while links are edited: they are drawn, and clicks go here. */
    editor: LinkEditor | undefined;
    /** Migration, which then sets the colours, and what can be selected. */
    overlay: Overlay | undefined;
    selected: number | null;
    streets: boolean;
    onselect: (zone: number | null) => void;
    onstreetsfailed: () => void;
  } = $props();

  maplibre.setWorkerUrl(workerUrl);
  const look = {
    light: { streets: 'https://tiles.openfreemap.org/styles/positron', ground: '#eef1f5', outline: '#ffffff', selected: '#1d2530', weak: '#7f8b9b', firm: '#10151c', links: ['#4d5a6b', '#0b6fc4', '#c2410c'], quiet: '#d3dbe5', flows: { any: '#1d2530', in: '#0b6fc4', out: '#b8420a' } },
    dark: { streets: 'https://tiles.openfreemap.org/styles/dark', ground: '#12171e', outline: '#12171e', selected: '#ffffff', weak: '#8b97a8', firm: '#ffffff', links: ['#b4c0d0', '#6fc3ff', '#ff9d4d'], quiet: '#2c3746', flows: { any: '#f2f5f9', in: '#6fc3ff', out: '#ff9d4d' } },
  };
  const blank = (ground: string): maplibre.StyleSpecification => ({
    version: 8,
    sources: {},
    layers: [{ id: 'ground', type: 'background', paint: { 'background-color': ground } }],
  });

  let holder: HTMLDivElement;
  let map = $state.raw<maplibre.Map>();
  /** Counts styles that are ready, so colours are reapplied after a change. */
  let ready = $state(0);
  let tip = $state<{ x: number; y: number; area: number; border?: { areas: [number, number]; share: number }; flow?: Flow }>();
  /** The link under the pointer, when one can be deleted. */
  let aimed = $state.raw<{ x: number; y: number; at: number }>();
  const EMPTY: FeatureCollection = { type: 'FeatureCollection', features: [] };
  const kinds = ['Share a border', 'Island linked automatically', 'Linked by you'];

  const colour: maplibre.ExpressionSpecification = [
    'match', ['coalesce', ['feature-state', 'colour'], -1],
    ...palette.flatMap((c, i) => [i, c]), '#8fa3ba',
  ] as unknown as maplibre.ExpressionSpecification;

  const shade = ['to-color', ['coalesce', ['feature-state', 'shade'], '#8fa3ba']] as unknown as maplibre.ExpressionSpecification;

  /** The link closest to a place on the screen, if one is near. */
  function nearestLink(m: maplibre.Map, { x, y }: { x: number; y: number }) {
    const NEAR = 6;
    if (!editor || !m.getLayer('links')) return undefined;
    let best: { x: number; y: number; at: number } | undefined;
    let least = Infinity;
    for (const { id } of m.queryRenderedFeatures([[x - NEAR, y - NEAR], [x + NEAR, y + NEAR]], { layers: ['links'] })) {
      const link = editor.links[id as number];
      if (!link) continue;
      const [p, q] = [m.project(data.centres[link[0]]), m.project(data.centres[link[1]])];
      const [dx, dy] = [q.x - p.x, q.y - p.y];
      const t = Math.min(1, Math.max(0, ((x - p.x) * dx + (y - p.y) * dy) / (dx * dx + dy * dy || 1)));
      const gap = Math.hypot(x - p.x - t * dx, y - p.y - t * dy);
      if (gap < least) [best, least] = [{ x, y, at: id as number }, gap];
    }
    return best;
  }

  const drawn = (links: Link[]): FeatureCollection => ({
    type: 'FeatureCollection',
    features: links.map(([a, b, kind], id) => ({
      type: 'Feature', id, properties: { kind }, geometry: { type: 'LineString', coordinates: [data.centres[a], data.centres[b]] },
    })),
  });

  onMount(() => {
    const m = new maplibre.Map({
      container: holder,
      style: blank(look[theme.name].ground),
      bounds: data.bounds,
      fitBoundsOptions: { padding: 30 },
      dragRotate: false,
      pitchWithRotate: false,
      attributionControl: { compact: true },
    });
    m.touchZoomRotate.disableRotation();
    m.addControl(new maplibre.NavigationControl({ showCompass: false }), 'top-right');
    if (data.located) m.addControl(new maplibre.ScaleControl());
    // Shows the whole map again when a panel opens beside it, until the person moves it.
    let moved = false;
    m.on('movestart', (e) => { if (e.originalEvent) moved = true; });
    m.on('resize', () => { if (!moved) m.fitBounds(data.bounds, { padding: 30, animate: false }); });
    m.on('mousemove', (e) => {
      aimed = editor?.mode === 'delete' ? nearestLink(m, e.point) : undefined;
      if (editor && typeof editor.first === 'number') {
        const to: [number, number] = [e.lngLat.lng, e.lngLat.lat];
        m.getSource<maplibre.GeoJSONSource>('draft')?.setData({ type: 'LineString', coordinates: [data.centres[editor.first], to] });
      }
    });
    m.on('mousemove', 'areas', (e) => {
      const id = e.features?.[0]?.id;
      m.getCanvas().style.cursor = 'pointer';
      // Lines are thin, so being near one is enough.
      const { x, y } = e.point;
      const line = m.getLayer('borders') && m.queryRenderedFeatures([[x - 3, y - 3], [x + 3, y + 3]], { layers: ['borders'] })[0]?.id;
      const arrow = m.getLayer('flows') && m.queryRenderedFeatures([[x - 3, y - 3], [x + 3, y + 3]], { layers: ['flows'] })[0]?.id;
      tip = id === undefined ? undefined : { x, y, area: Number(id), flow: typeof arrow === 'number' ? overlay?.flows[arrow] : undefined, border: typeof line === 'number' ? borders?.borders[line] : undefined };
    });
    m.on('mouseleave', 'areas', () => {
      m.getCanvas().style.cursor = '';
      tip = undefined;
    });
    m.on('click', (e) => {
      const id = m.getLayer('areas') && m.queryRenderedFeatures(e.point, { layers: ['areas'] })[0]?.id;
      if (editor) {
        const link = editor.mode === 'delete' ? nearestLink(m, e.point) : undefined;
        aimed = undefined;
        if (link) editor.onlink(editor.links[link.at]);
        else editor.onarea(typeof id === 'number' ? id : null);
        return;
      }
      const zone = typeof id === 'number' ? (overlay ?? zoning)?.zone_of[id] : undefined;
      onselect(zone === undefined || zone === selected ? null : zone);
    });
    map = m;
    return () => m.remove();
  });

  // Background: streets when wanted and possible, otherwise blank. Nothing is
  // requested from the internet while streets are off.
  $effect(() => {
    const m = map;
    if (!m) return;
    const wanted = streets && data.located;
    const colours = look[theme.name];
    let stale = false;
    (async () => {
      let style = blank(colours.ground);
      if (wanted) {
        try {
          const response = await fetch(colours.streets);
          if (!response.ok) throw new Error(response.statusText);
          style = await response.json();
        } catch {
          if (!stale) onstreetsfailed();
        }
      }
      if (stale) return;
      m.setStyle(style, { diff: false });
      m.once('style.load', () => {
        if (stale) return;
        // Zones go above everything except the labels that top the style.
        const layers = m.getStyle().layers;
        const names = layers.slice(layers.findLastIndex((l) => l.type !== 'symbol') + 1);
        const labels = names[0]?.id;
        if (theme.name === 'dark') {
          // The dark style's own labels are too dim to read over zones.
          for (const { id } of names) {
            m.setPaintProperty(id, 'text-color', '#eef2f7');
            m.setPaintProperty(id, 'text-halo-color', '#12171e');
            m.setPaintProperty(id, 'text-halo-width', 1.4);
          }
        }
        m.addSource('areas', { type: 'geojson', data: data.geojson, tolerance: 0.2 });
        m.addLayer({ id: 'areas', type: 'fill', source: 'areas', paint: { 'fill-color': colour, 'fill-opacity': wanted ? 0.62 : 0.9 } }, labels);
        // On maps with very many areas, outlines would hide the colours of towns
        // until the view is close enough.
        const width: maplibre.DataDrivenPropertyValueSpecification<number> =
          data.ids.length > 5000 ? ['interpolate', ['linear'], ['zoom'], 7, 0, 11, 0.6] : 0.6;
        m.addLayer({ id: 'outlines', type: 'line', source: 'areas', paint: { 'line-color': colours.outline, 'line-width': width, 'line-opacity': 0.8 } }, labels);
        const thickness = (scale: number): maplibre.ExpressionSpecification =>
          ['interpolate', ['linear'], ['get', 'share'], 0, scale < 1 ? 0 : 0.4, 0.5, 2 * scale, 1, 5 * scale];
        // Thicker and clearer for those that more good zonings have.
        m.addSource('borders', { type: 'geojson', data: { type: 'FeatureCollection', features: [] }, tolerance: 0.2 });
        m.addLayer({
          id: 'borders', type: 'line', source: 'borders', layout: { 'line-cap': 'round', 'line-sort-key': ['get', 'share'] },
          paint: {
            'line-color': ['interpolate', ['linear'], ['get', 'share'], 0, colours.weak, 1, colours.firm],
            'line-width': data.ids.length > 5000 ? ['interpolate', ['linear'], ['zoom'], 7, thickness(0.15), 12, thickness(1)] : thickness(1),
          },
        });
        m.addLayer({
          id: 'selected', type: 'line', source: 'areas',
          paint: { 'line-color': colours.selected, 'line-width': 2, 'line-opacity': ['case', ['boolean', ['feature-state', 'selected'], false], 1, 0] },
        });
        // Migration flows: the two of a pair lie side by side, each on its right.
        for (const [name, tint] of Object.entries(colours.flows)) m.addImage(`head-${name}`, arrowHead(tint, colours.ground), { pixelRatio: 2 });
        m.addSource('flows', { type: 'geojson', data: EMPTY, tolerance: 0 });
        m.addSource('heads', { type: 'geojson', data: EMPTY });
        const tint = ['match', ['get', 'way'], 'in', colours.flows.in, 'out', colours.flows.out, colours.flows.any] as unknown as maplibre.ExpressionSpecification;
        const side: maplibre.ExpressionSpecification = ['+', 1, ['/', ['get', 'width'], 2]];
        m.addLayer({ id: 'flows-edge', type: 'line', source: 'flows', layout: { 'line-sort-key': ['get', 'width'] }, paint: { 'line-color': colours.ground, 'line-width': ['+', 1.6, ['get', 'width']], 'line-offset': side, 'line-opacity': 0.8 } });
        m.addLayer({ id: 'flows', type: 'line', source: 'flows', layout: { 'line-sort-key': ['get', 'width'] }, paint: { 'line-color': tint, 'line-width': ['get', 'width'], 'line-offset': side } });
        m.addLayer({
          id: 'heads', type: 'symbol', source: 'heads',
          layout: {
            'icon-image': ['concat', 'head-', ['get', 'way']], 'icon-size': ['get', 'size'], 'icon-offset': ['get', 'shift'], 'icon-rotate': ['get', 'turn'],
            'icon-rotation-alignment': 'map', 'icon-allow-overlap': true, 'icon-ignore-placement': true,
          },
        });
        // Links between areas, while they are edited. Those that are not borders stand out.
        const large = data.ids.length > 5000;
        const kind = (values: (string | number)[]) => ['match', ['get', 'kind'], 1, values[1], 2, values[2], values[0]] as unknown as maplibre.ExpressionSpecification;
        m.addSource('links', { type: 'geojson', data: EMPTY, tolerance: 0 });
        m.addSource('centres', { type: 'geojson', data: EMPTY });
        m.addSource('aimed', { type: 'geojson', data: EMPTY });
        m.addSource('draft', { type: 'geojson', data: EMPTY });
        m.addLayer({
          id: 'links', type: 'line', source: 'links', layout: { 'line-cap': 'round', 'line-sort-key': ['get', 'kind'] },
          paint: { 'line-color': kind(colours.links), 'line-width': large ? ['interpolate', ['linear'], ['zoom'], 7, kind([0.2, 2, 2]), 12, kind([1.6, 3, 3])] : kind([1.4, 3, 3]) },
        });
        m.addLayer({
          id: 'centres', type: 'circle', source: 'centres',
          paint: { 'circle-color': colours.links[0], 'circle-radius': large ? ['interpolate', ['linear'], ['zoom'], 9, 0, 12, 3] : ['interpolate', ['linear'], ['zoom'], 5, 1.5, 9, 4] },
        });
        m.addLayer({ id: 'aimed', type: 'line', source: 'aimed', layout: { 'line-cap': 'round' }, paint: { 'line-color': '#e5484d', 'line-width': 5 } });
        m.addLayer({ id: 'draft', type: 'line', source: 'draft', layout: { 'line-cap': 'round' }, paint: { 'line-color': colours.links[2], 'line-width': 3, 'line-dasharray': [1, 2] } });
        ready += 1;
      });
    })();
    return () => (stale = true);
  });

  $effect(() => {
    if (!map || !ready) return;
    map.getSource<maplibre.GeoJSONSource>('borders')?.setData(borders?.lines ?? { type: 'FeatureCollection', features: [] });
  });

  const links = $derived(editor?.links);
  const first = $derived(editor?.first ?? null);
  const editing = $derived(!!editor);
  const target = $derived(aimed && links?.[aimed.at]);
  $effect(() => {
    if (!map || !ready) return;
    map.getSource<maplibre.GeoJSONSource>('links')?.setData(links ? drawn(links) : EMPTY);
    aimed = undefined;
  });
  // The areas step back, so that the graph can be seen.
  $effect(() => {
    if (!map || !ready || !map.getLayer('areas')) return;
    const colours = look[theme.name];
    map.setPaintProperty('areas', 'fill-color', editing ? colours.quiet : overlay ? shade : colour);
    map.getSource<maplibre.GeoJSONSource>('centres')?.setData(editing ? { type: 'MultiPoint', coordinates: data.centres } : EMPTY);
  });
  $effect(() => {
    if (!map || !ready) return;
    map.getSource<maplibre.GeoJSONSource>('aimed')?.setData(target ? drawn([target]) : EMPTY);
  });
  $effect(() => {
    if (!map || !ready || first !== null) return;
    map.getSource<maplibre.GeoJSONSource>('draft')?.setData(EMPTY);
  });

  const drawnFlows = $derived(overlay && flowLines(overlay, data.centres));
  $effect(() => {
    if (!map || !ready) return;
    map.getSource<maplibre.GeoJSONSource>('flows')?.setData(drawnFlows?.lines ?? EMPTY);
    map.getSource<maplibre.GeoJSONSource>('heads')?.setData(drawnFlows?.heads ?? EMPTY);
  });

  $effect(() => {
    if (!map || !ready) return;
    const m = map;
    if (!m.getSource('areas')) return;
    data.ids.forEach((_, id) => {
      const zone = (overlay ?? zoning)?.zone_of[id];
      m.setFeatureState({ source: 'areas', id }, { colour: zone === undefined || overlay ? -1 : zoning!.colours[zone], shade: zone === undefined ? null : (overlay?.shades[zone] ?? null), selected: editing ? id === first : zone !== undefined && zone === selected });
    });
  });
</script>

<div class="map" bind:this={holder} role="application" aria-label="Map of areas and zones"></div>
{#if aimed && target}
  <div class="tip" style:left="{aimed.x + 14}px" style:top="{aimed.y + 14}px">{data.ids[target[0]]} and {data.ids[target[1]]}<br />{kinds[target[2]]}. Click to delete.</div>
{:else if tip}
  <div class="tip" style:left="{tip.x + 14}px" style:top="{tip.y + 14}px">
    {#if tip.border}{data.ids[tip.border.areas[0]]} and {data.ids[tip.border.areas[1]]}<br />Separate in {(100 * tip.border.share).toFixed(0)}% of good zonings
    {:else if tip.flow && overlay}
      <strong>{overlay.name(tip.flow[0])} to {overlay.name(tip.flow[1])}: {show(tip.flow[2])} {tip.flow[2] === 1 ? 'mover' : 'movers'}</strong><br />{overlay.name(tip.flow[1])} to {overlay.name(tip.flow[0])}: {show(tip.flow[3])}
    {:else if overlay}<strong>{data.ids[tip.area]}</strong>{#if overlay.zones}<br />{overlay.name(overlay.zone_of[tip.area])}{/if}<br />{overlay.text(overlay.zone_of[tip.area])}
    {:else}<strong>{data.ids[tip.area]}</strong>{#if zoning}<br />Zone {zoning.zone_of[tip.area] + 1}{/if}{/if}
  </div>
{/if}

<style>
  .map { position: absolute; inset: 0; }
  .tip { position: absolute; z-index: 2; padding: 5px 9px; border-radius: 6px; background: var(--tip); color: var(--tip-ink); font-size: 13px; pointer-events: none; }
</style>
