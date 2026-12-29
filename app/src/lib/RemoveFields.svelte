<script lang="ts">
  import { onMount } from 'svelte';
  import * as api from './api';
  import Modal from './Modal.svelte';

  let { view, onclose, onremoved }: { view: api.View; onclose: () => void; onremoved: (view: api.View, names: string[]) => void } = $props();

  let uses = $state<Map<string, string>>();
  let chosen = $state<string[]>([]);
  let error = $state('');
  let busy = $state(false);

  onMount(async () => {
    try {
      uses = new Map(await api.fieldUses());
    } catch (e) {
      error = String(e);
    }
  });

  async function remove() {
    busy = true;
    error = '';
    try {
      const names = $state.snapshot(chosen);
      onremoved(await api.removeFields(names), names);
    } catch (e) {
      error = String(e);
    }
    busy = false;
  }
</script>

<Modal title="Remove fields" {onclose}>
  <p class="hint">Fields that a result or a rate needs stay in the project.</p>
  {#if error}<p class="warning" role="alert">{error}</p>{/if}
  {#if uses}
    <div class="fields">
      {#each view.fields as f (f.name)}
        {@render field(f.name, uses.get(f.name))}
      {/each}
    </div>
    {#if chosen.length}<p class="warning">This cannot be undone. The files that the fields came from are not touched.</p>{/if}
  {/if}
  <div class="row">
    <button class="primary" onclick={remove} disabled={busy || !chosen.length}>{chosen.length ? `Remove ${chosen.length} ${chosen.length === 1 ? 'field' : 'fields'}` : 'Tick what to remove'}</button>
    <button onclick={onclose} disabled={busy}>Cancel</button>
  </div>
</Modal>

{#snippet field(name: string, use: string | undefined)}
  <label class="check">
    <input type="checkbox" value={name} bind:group={chosen} disabled={!!use || busy} />
    <span>{name}{use ? `, needed for ${use}` : ''}</span>
  </label>
{/snippet}

<style>
  .fields { max-height: 320px; overflow: auto; display: grid; gap: 4px; align-content: start; }
</style>
