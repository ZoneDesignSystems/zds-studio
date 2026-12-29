<script lang="ts">
  import { web } from '$platform';
  import * as api from './api';
  import Modal from './Modal.svelte';

  let { settings, onclose, onsaved }: { settings?: api.AssistantSettings; onclose: () => void; onsaved: (settings: api.AssistantSettings) => void } = $props();

  const all: { id: api.Provider; name: string; address: string }[] = [
    { id: 'lm-studio', name: 'LM Studio, on this computer', address: 'http://127.0.0.1:1234/v1' },
    { id: 'ollama', name: 'Ollama, on this computer', address: 'http://127.0.0.1:11434/v1' },
    { id: 'anthropic', name: 'Claude (Anthropic)', address: '' },
    { id: 'open-ai', name: 'OpenAI', address: '' },
    { id: 'google', name: 'Gemini (Google)', address: '' },
    { id: 'open-router', name: 'OpenRouter, many models with one key', address: '' },
    { id: 'other', name: 'Another service like OpenAI', address: '' },
  ];
  const providers = web ? all.filter((p) => p.id === 'open-router') : all;
  // The form begins with what was saved.
  // svelte-ignore state_referenced_locally
  const saved = settings?.model;
  let provider = $state<api.Provider>(saved?.provider ?? providers[0].id);
  let address = $state(saved?.address ?? '');
  let model = $state(saved?.model ?? '');
  let key = $state('');
  let kept = $state(false);
  let forget = $state(false);
  // svelte-ignore state_referenced_locally
  let keep = $state(settings?.keeps_key ?? false);
  let models = $state.raw<string[]>([]);
  let looking = $state(false);
  let busy = $state(false);
  let said = $state<{ text: string; good: boolean }>();

  const here = $derived(provider === 'lm-studio' || provider === 'ollama');
  const chosen = $derived({ provider, address: address.trim(), model: model.trim() });
  const typed = $derived(key.trim() || null);
  let asked = 0;

  async function look() {
    const mine = ++asked;
    models = [];
    said = undefined;
    if (provider === 'other' && !address.trim()) return;
    kept = await api.assistantHasKey(chosen);
    if (mine !== asked || (!here && provider !== 'other' && provider !== 'open-router' && !kept && !typed)) return;
    looking = true;
    try {
      const found = await api.assistantModels(chosen, typed);
      if (mine === asked) {
        models = found;
        if (!model && here) model = found[0] ?? '';
      }
    } catch (e) {
      if (mine === asked) said = { text: String(e), good: false };
    }
    if (mine === asked) looking = false;
  }
  look();

  function change() {
    address = '';
    key = '';
    forget = false;
    looking = false;
    model = provider === saved?.provider ? saved.model : provider === 'anthropic' ? 'claude-opus-5-6' : '';
    if (provider === saved?.provider) address = saved.address;
    look();
  }

  async function run(work: () => Promise<void>) {
    busy = true;
    said = undefined;
    try {
      await work();
    } catch (e) {
      said = { text: String(e), good: false };
    }
    busy = false;
  }
</script>

<Modal title="Model for the assistant" {onclose}>
  <label>
    <span>Service</span>
    <select bind:value={provider} onchange={change}>
      {#each providers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
    </select>
  </label>
  {#if here || provider === 'other'}
    <label>
      <span>Address</span>
      <input bind:value={address} placeholder={providers.find((p) => p.id === provider)!.address || 'https://…/v1'} onchange={look} spellcheck="false" />
    </label>
  {/if}
  {#if !here}
    <label>
      <span>Key{provider === 'other' ? ', if the service needs one' : ''}</span>
      <input type="password" bind:value={key} placeholder={!kept ? '' : web ? 'In use. Type another to replace it.' : 'Saved. Type another to replace it.'} onchange={look} disabled={forget} autocomplete="off" />
    </label>
    {#if web}
      <label class="check"><input type="checkbox" bind:checked={keep} /><span>Keep the key in this browser</span></label>
      <p class="hint">{keep ? 'Anyone who uses this browser can then use your key. Do not do this on a shared computer.' : 'The key is forgotten when you close or reload this page.'} You make a key in your account at openrouter.ai, where you can also set a limit on what it may spend.</p>
    {:else if kept}<label class="check"><input type="checkbox" bind:checked={forget} /><span>Remove the saved key</span></label>{/if}
  {/if}
  <label>
    <span>Model</span>
    <input bind:value={model} list="models" placeholder={looking ? 'Looking for models' : ''} spellcheck="false" />
    <datalist id="models">{#each models as m (m)}<option value={m}></option>{/each}</datalist>
  </label>
  {#if here}
    <p class="hint">Nothing leaves this computer, except requests for public data. Choose a model that can use tools, and load it with a context of at least 16,000 tokens.</p>
  {:else}
    <p class="hint">Your messages and what the tools find, such as names of files and fields, totals and zones, go to this service, which may charge you. {#if provider === 'open-router'}OpenRouter passes them on to the company that runs the model; your privacy settings there decide which may. The list shows only models that can use tools.{' '}{/if}{web ? '' : "The key is kept by your computer's own key store."}{model === 'claude-opus-5-6' ? ' This model needs an account that allows data to be kept for 30 days.' : ''}</p>
  {/if}
  {#if said}<p class={said.good ? 'hint' : 'warning'} role="status">{said.text}</p>{/if}
  <div class="actions">
    <button onclick={() => run(async () => { await api.testAssistant(chosen, typed); said = { text: 'The model answers and can use tools.', good: true }; })} disabled={busy || !model.trim()}>{busy ? 'Waiting…' : 'Test'}</button>
    <span class="space"></span>
    <button onclick={onclose}>Cancel</button>
    <button class="primary" onclick={() => run(async () => onsaved(await api.saveAssistant(chosen, forget ? '' : typed, keep)))} disabled={busy || !model.trim() || (web && !kept && !typed)}>Save</button>
  </div>
</Modal>

<style>
  .space { flex: 1; }
</style>
