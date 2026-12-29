<script lang="ts">
  import { web } from '$platform';
  import * as api from './api';
  import AssistantSettings from './AssistantSettings.svelte';
  import CensusList from './CensusList.svelte';
  import { chat, decide, send, startAgain, type Entry, type Made } from './chat.svelte';

  let { shown, moves = false, onsettings, onsight }: {
    /** Asked when a message is sent. */
    shown: () => api.Shown;
    /** Shows the settings of a step in the Design panel. */
    onsettings?: (made: Made) => void;
    /** Shows migration that a step measured. */
    onsight?: (sight: api.Sight) => void;
    /** Whether the project has migration flows. */
    moves?: boolean;
  } = $props();

  let setting = $state(false);
  let jobs = $state<api.Job[]>([]);
  api.assistantJobs().then((j) => (jobs = j)).catch(() => {});
  /** The job that was sent last. */
  let began = $state('');
  const job = $derived(jobs.find((j) => j.name === chat.job));
  let list: HTMLDivElement;
  /** Whether to keep the newest message in view: not after scrolling up. */
  let following = true;

  const own = $derived(moves
    ? ['Which areas gain and lose most people?', 'Make zones that keep most moves inside', 'Which variables can I add to this project?']
    : ['What can I do with this project?', 'Which census variables can I add?']);
  if (!chat.settings) api.assistantSettings().then((s) => (chat.settings = s)).catch(() => {});

  const examples = ['Group small areas in Leeds into 12 zones with about the same population', 'Zones of England and Wales that keep people who move inside', 'What census variables are there?'];
  const ready = $derived(!!chat.settings?.model && !chat.settings.needs_key);
  const waiting = $derived(chat.answering && !chat.entries.some((e) => (e.who === 'step' && e.state === 'running') || (e.who === 'offer' && e.state === 'open')) && chat.entries.at(-1)?.who !== 'assistant');

  /** A job was chosen that the assistant does not know of yet. */
  const fresh = $derived(!!job && (chat.job !== began || !chat.entries.length));

  $effect(() => {
    // Any change to the conversation.
    JSON.stringify(chat.entries);
    if (following && list) list.scrollTop = list.scrollHeight;
  });

  function say(text: string, picked?: api.Picked[]) {
    if (!text.trim() || chat.answering) return;
    if (!ready) {
      setting = true;
      return;
    }
    following = true;
    send(text.trim(), shown(), picked);
  }

  function write() {
    // A job alone is enough to begin with.
    const text = chat.draft.trim() || (fresh ? `Help me with this: ${job!.title}` : '');
    if (chat.answering || !text) return;
    if (ready) chat.draft = '';
    if (ready) began = chat.job;
    say(text);
  }

  /** A new project needs a variable; one that is there can take anything. */
  const enough = (entry: Extract<Entry, { who: 'offer' }>) => entry.keep.some((k, n) => k && (entry.offer.adds || entry.offer.items[n].kind === 'variable'));

  /** Paragraphs and lists, with **strong** words. Anything else stays text. */
  function parts(text: string) {
    const found: { list: boolean; lines: string[] }[] = [];
    for (const line of text.split('\n')) {
      const item = line.match(/^\s*(?:[-*•]|\d+\.)\s+(.*)/);
      if (!line.trim()) continue;
      const last = found.at(-1);
      if (item && last?.list) last.lines.push(item[1]);
      else found.push({ list: !!item, lines: [item ? item[1] : line.replace(/^#+\s*/, '')] });
    }
    return found;
  }
</script>

{#snippet strong(line: string)}
  {#each line.split('**') as part, i}{#if i % 2}<strong>{part}</strong>{:else}{part}{/if}{/each}
{/snippet}

<div class="chat">
  <div class="top row">
    <span class="hint model" title={chat.settings?.model && `${chat.settings.model.model}. ${chat.settings.local ? 'It runs on this computer' : 'It runs at a service on the internet'}`}>
      {#if chat.settings?.model}{chat.settings.model.model} · {chat.settings.needs_key ? 'needs your key' : web ? 'through OpenRouter' : chat.settings.local ? 'on this computer' : 'online'}{:else}No model chosen{/if}
    </span>
    <button class="link" onclick={() => (setting = true)} disabled={chat.answering}>{ready ? 'Change' : 'Choose'}</button>
    {#if chat.entries.length}<button class="link" onclick={startAgain}>New chat</button>{/if}
  </div>
  <div class="list" bind:this={list} role="log" aria-label="Conversation" onscroll={({ currentTarget: l }) => (following = l.scrollTop + l.clientHeight > l.scrollHeight - 40)}>
    {#if !chat.entries.length}
      <p>What would you like to find out? The assistant {onsettings ? 'adds public data to this project,' : 'finds public data for the UK, makes the project'} and designs zones. You decide what is downloaded.</p>
      {#if ready}
        {#each onsettings ? own : examples as example (example)}<button class="choice" onclick={() => say(example)}>{example}</button>{/each}
      {:else}
        <p class="hint">{#if web}It needs a model, which you use through your own account at OpenRouter. The desktop app can also use a model on your own computer.{:else}It needs a model: one from a service such as Claude, OpenAI, Gemini or OpenRouter, or one that runs on this computer.{/if}</p>
        <button class="primary" onclick={() => (setting = true)}>{chat.settings?.model ? 'Type your key…' : 'Choose a model…'}</button>
      {/if}
      {#if web}<p class="hint">Your messages and what the tools find, such as names of files and fields, totals and zones, go to OpenRouter and the company that runs the model. Maps and tables themselves stay in this browser. Requests for public data go to the Office for National Statistics and Nomis.</p>{/if}
    {/if}
    {#each chat.entries as entry, i}
      {#if entry.who === 'person'}
        <p class="person">{entry.text}</p>
      {:else if entry.who === 'assistant'}
        <div class="said">
          {#each parts(entry.text) as part}
            {#if part.list}<ul>{#each part.lines as line}<li>{@render strong(line)}</li>{/each}</ul>{:else}<p>{@render strong(part.lines[0])}</p>{/if}
          {/each}
        </div>
      {:else if entry.who === 'step'}
        <p class="step hint" title={entry.problem}>
          <span class={entry.state} aria-hidden="true">{entry.state === 'done' ? '✓' : entry.state === 'failed' ? '–' : '●'}</span>
          {entry.title}{entry.times > 1 ? ` (${entry.times}×)` : ''}{entry.state === 'running' && entry.percent !== null ? `, ${entry.percent}%` : ''}{entry.state === 'failed' ? ' (did not work)' : ''}
          {#if entry.settings && onsettings}<button class="link" onclick={() => onsettings(entry.settings!)} title="Show in the Design panel what was used">Settings</button>{/if}
          {#if entry.sight && onsight}<button class="link" onclick={() => onsight(entry.sight!)} title="Show this migration on the map">Show</button>{/if}
        </p>
      {:else if entry.who === 'question'}
        <div class="stack question">
          <p>{entry.question}</p>
          {#if i === chat.entries.length - 1}
            {#each entry.choices as choice}<button class="choice" onclick={() => say(choice)} disabled={chat.answering}>{choice}</button>{/each}
          {/if}
        </div>
      {:else if entry.who === 'tables'}
        <CensusList tables={entry.tables} busy={chat.answering} onchoose={say} />
      {:else if entry.who === 'offer'}
        <details class="offer" open={entry.state === 'open'} aria-label="Data to download">
          <summary><strong>{entry.state === 'open' ? 'Download these data?' : entry.state === 'accepted' ? 'Data you accepted' : entry.state === 'declined' ? 'Data you declined' : 'Data that were offered'}</strong></summary>
          <div class="stack">
          {#each entry.offer.items as item, n}
            <div class="item">
              <label class="check">
                <input type="checkbox" bind:checked={entry.keep[n]} disabled={item.needed || entry.state !== 'open'} />
                <span>{item.title}</span>
              </label>
              <p class="hint">{item.detail}<br />{item.source}. {item.licence}. <button class="link" onclick={() => api.openSource(item.address).catch(() => {})} title={item.address}>Source</button>{#if item.copied}{' · '}<abbr title={item.copied}>Pre-downloaded</abbr>{/if}</p>
            </div>
          {/each}
          {#if entry.state === 'open'}
            <p class="hint">{#if web}{entry.offer.adds ? 'Added to' : 'Saved in the new'} project “{entry.offer.project}”, which this browser keeps.{:else}{entry.offer.adds ? `Added to the project “${entry.offer.project}”. The files are kept` : `Saved with the new project “${entry.offer.project}”`} in {chat.settings?.folder ?? 'your documents'}.{/if}</p>
            {#if !enough(entry)}<p class="warning">Keep at least one{entry.offer.adds ? '' : ' variable'}.</p>{/if}
            <div class="row">
              <button class="primary" onclick={() => decide(entry, true)} disabled={!enough(entry)}>Download</button>
              <button onclick={() => decide(entry, false)}>No, thanks</button>
            </div>
          {/if}
          </div>
        </details>
      {:else}
        <p class="warning" role="alert">{entry.text}</p>
      {/if}
    {/each}
    {#if waiting}<p class="hint">Thinking…</p>{/if}
  </div>
  <form class="write" onsubmit={(e) => { e.preventDefault(); write(); }}>
    {#if jobs.length}
      <label class="job"><span>Task topic</span>
        <select bind:value={chat.job} disabled={chat.answering} title={job?.about ?? 'Choose a topic to give the assistant a guide for it, or just write what you need'}>
          <option value="">Any question</option>
          {#each jobs as j (j.name)}<option value={j.name}>{j.title}</option>{/each}
        </select>
      </label>
      {#if fresh}<p class="hint about">{job!.about} Write your question, or just choose Send.</p>{/if}
    {/if}
    <textarea bind:value={chat.draft} rows="2" aria-label="Your message" placeholder="Write what you need"
      onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); write(); } }}></textarea>
    {#if chat.answering}<button type="button" onclick={() => api.chatStop()}>Stop</button>{:else}<button class="primary" disabled={!chat.draft.trim() && !fresh}>Send</button>{/if}
  </form>
</div>

{#if setting}
  <AssistantSettings settings={chat.settings} onclose={() => (setting = false)} onsaved={(next) => {
    const same = JSON.stringify(next.model) === JSON.stringify(chat.settings?.model);
    chat.settings = next;
    setting = false;
    // Another model cannot go on with this conversation.
    if (!same && chat.entries.length) startAgain();
  }} />
{/if}

<style>
  /* The column may not grow with its content, such as a long name of a model. */
  .chat { height: 100%; min-height: 0; display: grid; grid-template: auto minmax(0, 1fr) auto / minmax(0, 1fr); }
  .top { padding: 8px 14px; border-bottom: 1px solid var(--line); font-size: 12.5px; }
  .model { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .list { overflow: auto; padding: 14px; display: flex; flex-direction: column; gap: 10px; overflow-wrap: anywhere; }
  .list > :global(*) { flex: none; }
  .person { align-self: flex-end; max-width: 88%; padding: 8px 12px; border-radius: 12px 12px 2px 12px; background: var(--selected); white-space: pre-wrap; }
  .said { display: grid; gap: 6px; }
  .said ul { margin: 0; padding-left: 18px; display: grid; gap: 3px; }
  .step span { display: inline-block; width: 14px; }
  .step .link { font-size: inherit; margin-left: 4px; }
  .step .running { color: var(--accent); animation: pulse 1.2s infinite alternate; }
  @keyframes pulse { to { opacity: 0.3; } }
  @media (prefers-reduced-motion: reduce) { .step .running { animation: none; } }
  .question { gap: 8px; }
  .choice { text-align: left; border-color: var(--accent); }
  .offer { padding: 12px; border: 1px solid var(--accent); border-radius: 8px; }
  .offer summary { cursor: pointer; }
  .offer[open] summary { margin-bottom: 10px; }
  .item .hint { margin-left: 21px; }
  .item .link { font-size: inherit; }
  .item abbr { cursor: help; }
  .write { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 8px; align-items: end; padding: 12px 14px; border-top: 1px solid var(--line); }
  .job { grid-column: 1 / -1; display: flex; align-items: center; gap: 8px; font-size: 12.5px; }
  .job span { white-space: nowrap; }
  .job select { flex: 1; min-width: 0; }
  .about { grid-column: 1 / -1; margin: 0; }
  textarea { min-width: 0; resize: none; font: inherit; color: inherit; padding: 6px 8px; border: 1px solid var(--field-line); border-radius: 6px; background: var(--field); }
</style>
