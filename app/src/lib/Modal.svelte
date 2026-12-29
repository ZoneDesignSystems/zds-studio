<script lang="ts">
  import type { Snippet } from 'svelte';
  let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props();
  let dialog: HTMLDialogElement;
  $effect(() => dialog.showModal());
</script>

<dialog bind:this={dialog} {onclose} aria-label={title}>
  <div class="stack">
    <h2>{title}</h2>
    {@render children()}
  </div>
</dialog>
