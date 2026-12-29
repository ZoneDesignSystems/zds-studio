<script lang="ts">
  import { keptProjects, removeKept, type Kept } from '$platform';
  import * as api from './api';

  let { busy = false, current, onopen, oncount = () => {} }: {
    busy?: boolean;
    /** The project that is open, which cannot be opened or removed. */
    current?: string;
    onopen: (path: string) => void;
    oncount?: (projects: number) => void;
  } = $props();

  let projects = $state.raw<Kept[]>([]);
  let removing = $state('');
  let error = $state('');

  const look = () => keptProjects().then((found) => { projects = found; oncount(found.length); }, (e) => { error = String(e); });
  look();

  async function remove(path: string) {
    try {
      await removeKept(path);
    } catch (e) {
      error = String(e);
    }
    removing = '';
    await look();
  }
</script>

{#if projects.length}
  <ul>
    {#each projects as { path, bytes, changed } (path)}
      <li>
        {#if path === current}<strong>{api.fileName(path)}</strong> <span class="hint">open now</span>
        {:else if removing === path}
          <span>Remove {api.fileName(path)} for good?</span>
          <button onclick={() => remove(path)} disabled={busy}>Remove</button>
          <button onclick={() => (removing = '')}>Keep</button>
        {:else}
          <button class="link" onclick={() => onopen(path)} disabled={busy}>{api.fileName(path)}</button>
          <span class="hint">{new Date(changed).toLocaleString('en-GB', { dateStyle: 'short', timeStyle: 'short' })}, {api.showBytes(bytes)}</span>
          <button class="link" onclick={() => (removing = path)} disabled={busy} aria-label="Remove {api.fileName(path)}">Remove…</button>
        {/if}
      </li>
    {/each}
  </ul>
  <p class="hint">Kept only in this browser on this computer, where anyone who uses it can open them. Clearing the browser's data removes them, so export what matters.</p>
{/if}
{#if error}<p class="warning" role="alert">{error}</p>{/if}

<style>
  ul { margin: 0; padding: 0; list-style: none; display: grid; gap: 6px; overflow-wrap: anywhere; }
  li { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; }
  p { margin: 0; }
</style>
