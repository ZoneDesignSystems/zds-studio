<script lang="ts">
  import * as api from './api';

  let { sheets, sheet = $bindable(), onchoose, busy }: { sheets: api.Sheet[]; sheet: string; onchoose: () => void; busy: boolean } = $props();
</script>

{#if sheets.length > 1}
  <label>
    <span>Sheet of the workbook</span>
    <select bind:value={sheet} onchange={onchoose} disabled={busy}>
      <option value="" disabled>Choose</option>
      {#each sheets as s (s.name)}<option value={s.name}>{s.name} ({api.show(s.rows)} rows)</option>{/each}
    </select>
  </label>
{/if}
