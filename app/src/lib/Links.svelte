<script lang="ts">
  import { open, save } from '$platform';
  import * as api from './api';
  import type { LinkEditor } from './links';

  let { ids, contiguity, shape, edits, rule = $bindable(), linkIslands = $bindable(), editor = $bindable(), note, canUndo, busy, onedit, onload, onundo }: {
    /** Codes of the areas, in map order. */
    ids: string[];
    contiguity: api.Contiguity;
    shape: { pieces: number; isolated: number; links: number } | undefined;
    edits: api.LinkEdits;
    rule: api.Contiguity['rule'];
    linkIslands: boolean;
    editor: LinkEditor | undefined;
    note: string;
    canUndo: boolean;
    busy: boolean;
    /** Links two areas, or removes the link between them. */
    onedit: (areas: [number, number], link: boolean) => Promise<void>;
    /** Gives the map the links in a file. */
    onload: (path: string) => Promise<void>;
    onundo: () => void;
  } = $props();

  /** Changes to list; a loaded file can make very many. */
  const MOST = 200;
  let on = $state(false);
  let mode = $state<'add' | 'delete'>('add');
  let first = $state<number | null>(null);
  let links = $state.raw<api.Link[]>();
  let message = $state('');
  let saving = $state(false);
  const changes = $derived([...edits.linked.map((pair) => ({ pair, added: true })), ...edits.unlinked.map((pair) => ({ pair, added: false }))]);

  $effect(() => {
    if (busy) on = false;
  });

  $effect(() => {
    if (!on) {
      links = undefined;
      return;
    }
    let stale = false;
    api.links(contiguity).then(
      (found) => !stale && (links = found),
      (e) => !stale && (message = String(e)),
    );
    return () => (stale = true);
  });

  $effect(() => {
    editor = on && links ? { mode, links, first, onarea, onlink } : undefined;
  });

  function toggle() {
    first = null;
    message = '';
    on = !on;
  }

  function choose(next: 'add' | 'delete') {
    mode = next;
    first = null;
    message = '';
  }

  const change = (areas: [number, number], link: boolean, done: string) => work(() => onedit(areas, link), done);

  async function work(job: () => Promise<void>, done: string) {
    // One at a time, so that each edit builds on the last.
    if (saving) return;
    saving = true;
    try {
      await job();
      message = done;
    } catch (e) {
      message = String(e);
    }
    saving = false;
  }

  function onarea(area: number | null) {
    if (mode !== 'add') return;
    if (area === null || area === first) {
      first = null;
      message = '';
    } else if (first === null) {
      first = area;
      message = '';
    } else {
      const [a, b] = [Math.min(first, area), Math.max(first, area)];
      first = null;
      if (links!.some((l) => l[0] === a && l[1] === b)) message = `${ids[a]} and ${ids[b]} are linked already.`;
      else change([a, b], true, `Linked ${ids[a]} and ${ids[b]}.`);
    }
  }

  function onlink([a, b]: api.Link) {
    if (mode === 'delete') change([a, b], false, `Deleted the link between ${ids[a]} and ${ids[b]}.`);
  }

  async function saveFile() {
    const path = await save({ title: 'Save links', defaultPath: 'links.csv', filters: [{ name: 'CSV table', extensions: ['csv'] }] });
    if (path) await work(() => api.exportLinks(contiguity, path), `Saved ${api.fileName(path)}.`);
  }

  async function loadFile() {
    const path = await open({ title: 'Load links', filters: [{ name: 'Table of neighbours', extensions: ['csv', 'con', 'txt'] }] });
    first = null;
    if (path) await work(() => onload(path), `The map now has the links in ${api.fileName(path)}.`);
  }

  function takeBack(pair: [string, string], added: boolean) {
    const areas: [number, number] = [ids.indexOf(pair[0]), ids.indexOf(pair[1])];
    change(areas, !added, added ? `Deleted the link between ${pair.join(' and ')}.` : `Linked ${pair.join(' and ')} again.`);
  }
</script>

<svelte:window onkeydown={(e) => { if (on && e.key === 'Escape') { if (first !== null) first = null; else on = false; } }} />

<section class="stack">
  <h2>Neighbours</h2>
  <p class="hint">Zones can only join areas that are linked.{shape ? ` This map has ${api.show(shape.links)} links.` : ''}</p>
  {#if shape && shape.pieces > 1}
    <p class="warning">The map has {shape.pieces} separate pieces ({shape.isolated} single-area islands). Zones cannot cross the gaps unless you link them.</p>
  {/if}
  <label>
    <span>Link areas that share</span>
    <select bind:value={rule}><option value="rook">a stretch of border</option><option value="queen">a border or a corner</option></select>
  </label>
  {#if linkIslands || (shape && shape.pieces > 1)}
    <label class="check"><input type="checkbox" bind:checked={linkIslands} /><span>Link islands to their nearest neighbour</span></label>
  {/if}
  <button onclick={toggle} aria-pressed={on} disabled={!ids.length}>{on ? 'Finish editing' : 'Edit links on the map'}</button>
  {#if on}
    <div class="modes" role="group" aria-label="What a click does">
      <button aria-pressed={mode === 'add'} onclick={() => choose('add')}>Add a link</button>
      <button aria-pressed={mode === 'delete'} onclick={() => choose('delete')}>Delete a link</button>
    </div>
    <p role="status">
      {#if !links}Drawing the links
      {:else if mode === 'delete'}Click a line on the map to delete it.
      {:else if first === null}Click the first area.
      {:else}Now click the area to link with {ids[first]}.{/if}
    </p>
    <div class="key"><span><i class="border"></i>Border</span><span><i class="island"></i>Island link</span><span><i class="hand"></i>Your link</span></div>
  {/if}
  {#if message}<p class="hint" role="status">{message}</p>{/if}
  {#if note}<p class="warning" role="status">{note}</p>{/if}
  {#if changes.length}
    <details open={changes.length <= 8}>
      <summary>Your changes: {edits.linked.length} added, {edits.unlinked.length} deleted</summary>
      <ul>
        {#each changes.slice(0, MOST) as { pair, added } (pair.join('|'))}
          <li><span>{added ? 'Added' : 'Deleted'}: {pair[0]} – {pair[1]}</span><button class="link" onclick={() => takeBack(pair, added)} disabled={saving}>{added ? 'Delete' : 'Restore'}</button></li>
        {/each}
        {#if changes.length > MOST}<li>And {api.show(changes.length - MOST)} more</li>{/if}
      </ul>
    </details>
  {/if}
  <div class="modes">
    <button onclick={saveFile} disabled={!shape || saving} title="Every pair of neighbours, as a CSV table">Save links…</button>
    <button onclick={loadFile} disabled={!shape || saving} title="A table whose first two columns hold every pair of neighbours">Load links…</button>
  </div>
  <p class="hint">Links are kept in this project. Save them to a file to use them in another project of the same map.</p>
  {#if canUndo}<button onclick={() => { onundo(); first = null; message = 'Undone.'; }} disabled={saving}>Undo last change</button>{/if}
</section>

<style>
  section { padding: 16px; border-bottom: 1px solid var(--line); }
  h2 { font-size: 15px; }
  summary { cursor: pointer; color: var(--accent); }
  .modes { display: flex; gap: 6px; }
  .modes button { flex: 1; padding-inline: 8px; }
  [aria-pressed='true'] { background: var(--selected); border-color: var(--accent); }
  .key { display: flex; flex-wrap: wrap; gap: 4px 14px; font-size: 12.5px; }
  .key span { display: flex; align-items: center; gap: 6px; }
  .key i { width: 22px; height: 3px; border-radius: 2px; }
  .key .border { background: var(--link-border); }
  .key .island { background: var(--link-island); }
  .key .hand { background: var(--link-hand); }
  ul { margin: 6px 0 0; padding: 0; list-style: none; display: grid; gap: 4px; max-height: 190px; overflow: auto; font-size: 13px; }
  li { display: flex; justify-content: space-between; gap: 8px; overflow-wrap: anywhere; }
</style>
