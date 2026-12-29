<script lang="ts">
  import { open, saveProject, web, whenNotKept } from '$platform';
  import { tick } from 'svelte';
  import AddFields from './lib/AddFields.svelte';
  import * as api from './lib/api';
  import Assistant from './lib/Assistant.svelte';
  import { chat, followMigration, followProjects, type Made, type Step } from './lib/chat.svelte';
  import CopyProject from './lib/CopyProject.svelte';
  import KeptProjects from './lib/KeptProjects.svelte';
  import Modal from './lib/Modal.svelte';
  import AddFlows from './lib/AddFlows.svelte';
  import Design from './lib/Design.svelte';
  import MapView from './lib/MapView.svelte';
  import type { Overlay } from './lib/migration';
  import MigrationPanel from './lib/MigrationPanel.svelte';
  import NewProject from './lib/NewProject.svelte';
  import RemoveFields from './lib/RemoveFields.svelte';
  import Results from './lib/Results.svelte';
  import StudyView from './lib/StudyView.svelte';
  import type { LinkEditor } from './lib/links';
  import logo from './lib/logo.svg';
  import { switchTheme, theme } from './lib/theme.svelte';

  let view = $state.raw<api.View>();
  let map = $state.raw<api.MapData>();
  let runId = $state<number>();
  let rank = $state(1);
  /** The study shown in place of a run. */
  let studyId = $state<number>();
  let kept = $state('best');
  let solutions = $state.raw<api.Solution[]>([]);
  let zoning = $state.raw<api.Zoning>();
  let borders = $state.raw<api.Borders>();
  let selected = $state<number | null>(null);
  let dialog = $state<'new' | 'map' | 'csv' | 'copy' | 'flows' | 'remove' | 'open'>();
  let message = $state('');
  whenNotKept((problem) => (message = `The browser could not keep this project, perhaps because its storage is full. Use Export project to save it. (${problem})`));
  let opening = $state(false);
  /** Size of the demo that is being downloaded. */
  let loading = $state(0);
  /** How many the browser keeps. */
  let projects = $state(0);
  let running = $state(false);
  /** Zonings are being compared for migration. */
  let comparing = $state(false);
  const working = $derived(running || comparing);
  let streets = $state(localStorage.getItem('streets') !== 'off');
  let recent = $state<string[]>(JSON.parse(localStorage.getItem('recent') ?? '[]'));
  /** Set while links are edited on the map. */
  /** Whether the right side shows migration, and what it puts on the map. */
  let migrating = $state(false);
  let overlay = $state.raw<Overlay>();
  let editor = $state.raw<LinkEditor>();
  let design = $state<ReturnType<typeof Design>>();
  let moves = $state<ReturnType<typeof MigrationPanel>>();

  /** Whether the left side, or the first screen, shows the assistant. */
  let assisting = $state(false);

  /** What the assistant should know about the window. */
  const context = $derived.by(() => {
    if (!view) return 'No project is open yet.';
    const shown = studyId !== undefined ? `The window shows study ${studyId}, zoning "${kept}".` : runId !== undefined ? `The window shows run ${runId}, result ${rank}.` : 'It shows no design.';
    return `This project is already made and open: ${view.path}. ${shown}`;
  });

  /** The Design panel as the assistant last knew it. */
  let known = '';
  const panelNow = () => JSON.stringify(design?.panel() ?? null);

  function shown(): api.Shown {
    known = panelNow();
    const run = view?.runs.find((r) => r.id === runId);
    const study = view?.studies.find((s) => s.id === studyId);
    const m = migrating ? moves?.now() : undefined;
    const migration = m ? ` The Migration panel shows the flows "${m.flows}" between ${m.zones ? 'the zones of that design' : 'areas'}, ${m.population ? `with rates for ${m.population}` : 'without a population for rates'}${m.indicator ? `, coloured by ${m.indicator}` : ''}${m.place ? `, with ${m.place} selected` : ''}.${m.least === 1 ? '' : ` There at least ${m.least} movers connect two places.`}` : '';
    return {
      context: context + migration, moves: m ? { flows: m.flows, least: m.least } : null, project: view?.path ?? null, panel: design?.panel() ?? null,
      design: study ? [`study ${study.id}`, study.spec] : run ? [`run ${run.id}`, run.spec] : null,
    };
  }

  /** Puts what the assistant used into the Design panel, unless the person changed something there in the meantime. */
  function bring(made: Made, step?: Step) {
    if (step) step.settings = made;
    if (panelNow() !== known) {
      message = 'You changed the Design panel while the assistant was working, so your settings were kept. Those of the assistant are behind "Settings" in the conversation.';
      return;
    }
    design?.load(made.name, made.spec);
    known = panelNow();
  }

  /** Shows the settings of a step of the assistant. */
  async function look(made: Made) {
    if (made.project !== view?.path) {
      message = `These settings belong to ${api.fileName(made.project)}, which is not open.`;
      return;
    }
    design?.load(made.name, made.spec);
    assisting = false;
    if (made.run !== undefined && made.run !== runId) {
      toMigration(false);
      await showRun(made.run);
    }
  }

  /** Shows what the assistant did, without a new map if it is the same project. */
  async function follow(path: string, step?: Step) {
    try {
      const next = await api.openProject(path);
      if (next.path !== view?.path) {
        await show(next);
        known = panelNow();
        return;
      }
      const old = view;
      view = next;
      await tick();
      const [run, study, tried] = [next.runs.at(-1), next.studies.at(-1), next.explorations.at(-1)];
      if (run && run.id !== old.runs.at(-1)?.id) {
        toMigration(false);
        bring({ project: next.path, name: run.scenario, spec: run.spec, run: run.id }, step);
        await showRun(run.id);
      } else if (study && study.id !== old.studies.at(-1)?.id) {
        toMigration(false);
        bring({ project: next.path, name: study.scenario, spec: study.spec }, step);
        await showStudy(study.id);
      } else if (tried && tried.id !== old.explorations.at(-1)?.id) {
        // With the curve, and at the number that it suggests.
        bring({ project: next.path, name: tried.scenario, spec: { ...tried.spec, zones: api.startingNumber(tried) ?? tried.spec.zones } }, step);
      } else if (next.flows.length > old.flows.length || (next.scales.at(-1)?.id ?? 0) > (old.scales.at(-1)?.id ?? 0)) {
        if (!migrating) toMigration(true);
      }
    } catch (e) {
      message = String(e);
    }
  }
  /** Shows migration that the assistant measured. */
  async function see(sight: api.Sight) {
    if (!view || sight.project !== view.path) return;
    const places = sight.places;
    if (places.kind === 'run' && (studyId !== undefined || runId !== places.run || rank !== places.rank)) {
      await showRun(places.run);
      if (places.rank !== 1) await showRank(places.rank);
    }
    if (!migrating) toMigration(true);
    await tick();
    moves?.look(sight);
  }

  // One after another, since each replaces what is open.
  let followed = Promise.resolve();
  followProjects((path, step) => (followed = followed.then(() => follow(path, step))));
  followMigration((sight) => (followed = followed.then(() => see(sight)).catch((e) => { message = String(e); })));

  function setStreets(on: boolean) {
    streets = on;
    localStorage.setItem('streets', on ? 'on' : 'off');
  }

  function remember(path: string, keep = true) {
    // Browsers forget where files came from.
    if (web) return;
    recent = [...(keep ? [path] : []), ...recent.filter((p) => p !== path)].slice(0, 6);
    localStorage.setItem('recent', JSON.stringify(recent));
  }

  async function show(next: api.View) {
    dialog = undefined;
    // Closing the old project first gives the new one a fresh map and form.
    view = undefined;
    map = undefined;
    zoning = undefined;
    borders = undefined;
    editor = undefined;
    migrating = false;
    overlay = undefined;
    runId = undefined;
    studyId = undefined;
    selected = null;
    message = '';
    remember(next.path);
    try {
      map = await api.loadMap();
    } catch (e) {
      message = `The map cannot be drawn: ${e}`;
    }
    view = next;
    await tick();
    const last = next.runs.at(-1);
    if (last) {
      design?.load(last.scenario, last.spec);
      await showRun(last.id);
    } else if (next.studies.length) {
      const study = next.studies.at(-1)!;
      design?.load(study.scenario, study.spec);
      await showStudy(study.id);
    } else if (next.flows.length) {
      toMigration(true);
    }
  }

  async function openPath(path: string) {
    opening = true;
    message = '';
    try {
      await show(await api.openProject(path));
    } catch (e) {
      message = String(e);
      remember(path, false);
    }
    opening = false;
  }

  async function help() {
    try {
      await api.openManual();
    } catch (e) {
      message = String(e);
    }
  }

  async function tryDemo(demo: 'zones' | 'migration') {
    const path = await saveProject('Save the demo project as', demo === 'zones' ? 'England demo.gpkg' : 'UK migration demo.gpkg');
    if (!path) return;
    opening = true;
    loading = demo === 'zones' ? 18 : 7;
    message = '';
    try {
      await show(await api.createDemo(path, demo));
      message ||= demo === 'migration'
        ? 'Moves between districts of the United Kingdom: 2001 from the census, later years from mid-year estimates. Source: Office for National Statistics. Contains National Statistics data and OS data © Crown copyright and database right, under the Open Government Licence v3.0.'
        : 'Census 2021 counts for small areas (LSOAs) in England. Contains National Statistics data and OS data © Crown copyright and database right 2026, under the Open Government Licence v3.0.';
    } catch (e) {
      message = String(e);
    }
    loading = 0;
    opening = false;
  }

  async function chooseProject() {
    const path = await open({ title: 'Open a project', filters: [{ name: 'ZDS project', extensions: ['gpkg'] }] });
    if (path) await openPath(path);
  }

  async function showRun(id: number) {
    studyId = undefined;
    runId = id;
    solutions = await api.solutions(id);
    await showRank(1);
  }

  async function showRank(next: number) {
    const id = runId!;
    rank = next;
    selected = null;
    try {
      const found = await api.zoning(id, next);
      // Ignore answers that arrive after another choice was made.
      if (id === runId && next === rank && studyId === undefined) zoning = found;
    } catch (e) {
      message = String(e);
    }
  }

  async function showStudy(id: number, which = 'best') {
    studyId = id;
    kept = which;
    selected = null;
    try {
      const found = await api.studyZoning(id, which);
      if (id === studyId && which === kept) zoning = found;
    } catch (e) {
      message = String(e);
    }
  }

  /** The zoning that was shown last, for which migration can be worked out. */
  const zones = $derived<api.Places | undefined>(
    studyId !== undefined ? { kind: 'study', study: studyId, kept } : runId !== undefined ? { kind: 'run', run: runId, rank } : undefined);
  const results = $derived((runId ?? studyId) !== undefined);

  function toMigration(on: boolean) {
    migrating = on;
    overlay = undefined;
    selected = null;
  }

  const changed = $derived(view?.sources.filter((s) => s.state === 'changed') ?? []);
</script>

{#snippet themeButton()}
  <button onclick={switchTheme}>{theme.name === 'dark' ? 'Light theme' : 'Dark theme'}</button>
{/snippet}

{#snippet helpButton()}
  <button onclick={help} title={web ? 'Open the guide' : 'Open the user manual (PDF)'}>Help</button>
{/snippet}

{#if !view && assisting}
  <div class="studio assisting">
    <header>
      <img src={logo} alt="" width="26" height="26" />
      <h1>ZDS Studio</h1>
      <span class="space"></span>
      {@render themeButton()}
      <button onclick={() => (assisting = false)}>Start screen</button>
      {@render helpButton()}
    </header>
    <aside class="left"><Assistant {shown} /></aside>
    <main class="empty">
      {#if message}<p class="warning" role="alert">{message}</p>{:else}<p class="hint">The map appears here when the project is ready.</p>{/if}
    </main>
  </div>
{:else if !view}
  <main class="welcome">
    <div class="card stack">
      <img src={logo} alt="" width="84" height="84" />
      <h1>ZDS Studio</h1>
      <p>Group small areas into zones.</p>
      <div class="row">
        <button class="primary" onclick={() => (dialog = 'new')} disabled={opening}>New project…</button>
        <button onclick={chooseProject} disabled={opening}>Open project…</button>
        <span class="space"></span>
        {@render themeButton()}
        {@render helpButton()}
      </div>
      {#if !web}
        <div class="row">
          <button onclick={() => (assisting = true)} disabled={opening}>Ask the assistant…</button>
          <span class="hint">Say what you need. It finds public data and makes the project.</span>
        </div>
      {/if}
      <div class="row">
        <span>Or try a demo:</span>
        <button onclick={() => tryDemo('zones')} disabled={opening} title="33,755 areas of England with Census 2021 counts">Zones demo…</button>
        <button onclick={() => tryDemo('migration')} disabled={opening} title="Moves between 406 districts of the United Kingdom, 2001 to 2010">Migration demo…</button>
      </div>
      {#if opening}<p class="hint">{web && loading ? `Getting the demo, about ${loading} MB` : 'Opening the project'}</p>{/if}
      {#if web}<p class="hint">Everything runs in this browser, and your files stay on this computer. Up to 35,672 areas (the LSOAs of England and Wales) and 7,264 zones; the desktop app has no such limits.</p>{/if}
      {#if message}<p class="warning" role="alert">{message}</p>{/if}
      {#if web}
        {#if projects}<h2>Your projects</h2>{/if}
        <KeptProjects busy={opening} onopen={openPath} oncount={(n) => (projects = n)} />
      {/if}
      {#if recent.length}
        <h2>Recent projects</h2>
        <ul>
          {#each recent as path (path)}
            <li><button class="link" onclick={() => openPath(path)} disabled={opening}>{api.fileName(path)}</button> <span class="hint">{path}</span></li>
          {/each}
        </ul>
      {/if}
    </div>
  </main>
{:else}
  <div class={['studio', (results || migrating) && 'with-results', assisting && 'assisting']}>
    <header>
      <img src={logo} alt="" width="26" height="26" />
      <h1 title={view.path}>{api.fileName(view.path)}</h1>
      <span class="hint">{api.show(view.areas)} areas{view.lite ? ', lite copy without source data' : ''}</span>
      <span class="space"></span>
      <label class="check" title={map?.located ? 'Street maps come from OpenFreeMap over the internet' : 'This map has no known coordinate system'}>
        <input type="checkbox" checked={streets && !!map?.located} disabled={!map?.located} onchange={(e) => setStreets(e.currentTarget.checked)} />
        <span>Street map</span>
      </label>
      {@render themeButton()}
      <button onclick={() => (dialog = 'new')} disabled={working}>New…</button>
      <button onclick={() => (web ? (dialog = 'open') : chooseProject())} disabled={working}>Open…</button>
      <button onclick={() => (dialog = 'copy')} disabled={working}>Export project…</button>
      {@render helpButton()}
    </header>
    <aside class="left">
      {#if !web}
        <div class="tabs" role="group" aria-label="How to work">
          <button aria-pressed={!assisting} onclick={() => (assisting = false)}>Design</button>
          <button aria-pressed={assisting} onclick={() => (assisting = true)}>Assistant{chat.answering && !assisting ? ' …' : ''}</button>
        </div>
      {/if}
      {#if assisting}<div class="fill"><Assistant {shown} moves={!!view.flows.length} onsettings={look} onsight={see} /></div>{/if}
      <!-- Kept while hidden, with all that was typed. -->
      <div class="by-hand" hidden={assisting}>
      <section class="stack data">
        <h2>Data</h2>
        {#if view.fields.length > 12}
          <details class="hint"><summary>{view.fields.length} fields</summary>{view.fields.map((f) => f.name).join(', ')}</details>
        {:else}
          <p class="hint">{view.fields.length ? `Fields: ${view.fields.map((f) => f.name).join(', ')}` : 'No fields yet.'}</p>
        {/if}
        <button onclick={() => (dialog = 'map')} disabled={working}>Add fields from map…</button>
        <button onclick={() => (dialog = 'csv')} disabled={working}>Add table…</button>
        <button onclick={() => (dialog = 'flows')} disabled={working}>Add migration flows…</button>
        {#if view.fields.length}<button onclick={() => (dialog = 'remove')} disabled={working || chat.answering}>Remove fields…</button>{/if}
        {#if view.flows.length && !migrating && !results}<button onclick={() => toMigration(true)}>Show migration</button>{/if}
      </section>
      <Design bind:this={design} bind:running bind:editor blocked={comparing} {view} ids={map?.ids ?? []} onfinished={(run, next) => { view = next; toMigration(false); showRun(run); }} onexplored={(next) => (view = next)}
        onstudied={(study, next) => { view = next; toMigration(false); showStudy(study); }} />
      </div>
    </aside>
    <main>
      {#if map}
        <MapView data={map} zoning={editor ? undefined : zoning} borders={editor || migrating ? undefined : borders} overlay={editor ? undefined : overlay} {editor} {selected} {streets} onselect={(z) => (selected = z)}
          onstreetsfailed={() => (message = 'The street map could not be loaded, so the plain background is shown. Everything else works without it.')} />
      {/if}
      {#if message || changed.length}
        <div class="notice" role="status">
          <span>{message || `${api.fileName(changed[0].path)} has changed since it was imported. This project still uses the copy taken then.`}</span>
          {#if message}<button class="link" onclick={() => (message = '')}>Dismiss</button>{/if}
        </div>
      {/if}
    </main>
    {#if results || migrating}
      <aside class="right">
        {#if results && ((view.runs.length && view.studies.length) || view.flows.length)}
          <div class="tabs" role="group" aria-label="What to show">
            {#if view.runs.length}<button aria-pressed={!migrating && studyId === undefined} onclick={() => { const same = studyId === undefined && migrating; toMigration(false); if (!same) showRun(runId ?? view!.runs.at(-1)!.id); }}>Runs</button>{/if}
            {#if view.studies.length}<button aria-pressed={!migrating && studyId !== undefined} onclick={() => { const same = studyId !== undefined && migrating; toMigration(false); if (!same) showStudy(studyId ?? view!.studies.at(-1)!.id); }}>All zonings</button>{/if}
            {#if view.flows.length}<button aria-pressed={migrating} onclick={() => { if (!migrating) toMigration(true); }}>Migration</button>{/if}
          </div>
        {/if}
        {#if migrating}
          <MigrationPanel bind:this={moves} {view} {zones} {selected} busy={working} bind:comparing contiguity={() => design!.currentLinks()} onselect={(place) => (selected = place)} onoverlay={(o) => (overlay = o)}
            onview={(next) => { view = next; if (!next.flows.length) toMigration(false); }} onmessage={(text) => (message = text)} />
        {:else if studyId !== undefined}
          <StudyView {view} {studyId} {kept} {zoning} busy={working} onborders={(b) => (borders = b)} onstudy={showStudy} onkept={(which) => showStudy(studyId!, which)}
            onreuse={(s) => design?.load(s.scenario, s.spec, true)} onmessage={(text) => (message = text)} />
        {:else if runId !== undefined}
        <Results {view} {runId} {rank} {solutions} {zoning} {selected} busy={working} onborders={(b) => (borders = b)}
          onrun={showRun} onrank={showRank} onselect={(z) => (selected = z)}
          onreuse={(r) => design?.load(r.scenario, r.spec, true)} onmessage={(text) => (message = text)} />
        {/if}
      </aside>
    {/if}
  </div>
{/if}

{#if dialog === 'new'}<NewProject onclose={() => (dialog = undefined)} oncreated={show} />{/if}
{#if view && dialog === 'open'}
  <Modal title="Open a project" onclose={() => (dialog = undefined)}>
    <KeptProjects busy={opening} current={view.path} onopen={openPath} />
    {#if message}<p class="warning" role="alert">{message}</p>{/if}
    <div class="actions">
      <button onclick={() => (dialog = undefined)}>Cancel</button>
      <button class="primary" onclick={chooseProject} disabled={opening}>Choose a file…</button>
    </div>
  </Modal>
{/if}
{#if view && dialog === 'copy'}
  <CopyProject {view} shown={studyId === undefined && runId !== undefined ? { run: runId, rank } : undefined} onclose={() => (dialog = undefined)} ondone={(text) => { dialog = undefined; message = text; }} />
{/if}
{#if view && dialog === 'remove'}
  <RemoveFields {view} onclose={() => (dialog = undefined)} onremoved={(next, names) => { design?.forget(names); view = next; dialog = undefined; message = `Removed ${names.length === 1 ? names[0] : `${names.length} fields`}.`; }} />
{/if}
{#if view && dialog === 'flows'}
  <AddFlows {view} onclose={() => (dialog = undefined)} onadded={(next, text) => { view = next; dialog = undefined; message = text; if (!migrating) toMigration(true); }} />
{/if}
{#if view && (dialog === 'map' || dialog === 'csv')}
  <AddFields from={dialog} {view} onclose={() => (dialog = undefined)} onadded={(next, text) => { view = next; dialog = undefined; message = text; }} />
{/if}

<style>
  .welcome { height: 100%; display: grid; place-items: center; padding: 24px; }
  .card { width: min(620px, 100%); padding: 36px; border-radius: 12px; background: var(--panel); box-shadow: 0 2px 16px var(--shadow); }
  .card button { white-space: nowrap; }
  .card h1 { font-size: 26px; }
  .card h2 { font-size: 14px; margin-top: 10px; }
  ul { margin: 0; padding: 0; list-style: none; display: grid; gap: 6px; overflow-wrap: anywhere; }
  .studio { height: 100%; display: grid; grid-template: auto minmax(0, 1fr) / var(--left, 310px) minmax(0, 1fr); }
  .studio.with-results { grid-template-columns: var(--left, 310px) minmax(0, 1fr) 340px; }
  .studio.assisting { --left: 370px; }
  .empty { display: grid; place-items: center; padding: 24px; }
  header { grid-column: 1 / -1; display: flex; align-items: center; gap: 10px; padding: 8px 14px; background: var(--panel); border-bottom: 1px solid var(--line); }
  header h1 { font-size: 16px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  header button, header label { flex: none; }
  .space { flex: 1; }
  aside { min-height: 0; background: var(--panel); }
  .data { padding: 16px; border-bottom: 1px solid var(--line); overflow-wrap: anywhere; }
  .data h2 { font-size: 15px; }
  .data summary { cursor: pointer; color: var(--accent); }
  .left { display: flex; flex-direction: column; border-right: 1px solid var(--line); }
  .left > :global(:last-child), .fill { flex: 1; min-height: 0; }
  .by-hand { overflow: auto; }
  .by-hand[hidden] { display: none; }
  .right { border-left: 1px solid var(--line); display: flex; flex-direction: column; }
  .right > :global(:last-child) { flex: 1; min-height: 0; }
  .tabs { display: flex; gap: 6px; padding: 10px 16px; border-bottom: 1px solid var(--line); }
  .tabs button { flex: 1; }
  .tabs [aria-pressed='true'] { background: var(--selected); border-color: var(--accent); }
  .studio main { position: relative; min-width: 0; }
  .notice { position: absolute; z-index: 3; left: 12px; right: 60px; top: 12px; width: fit-content; display: flex; gap: 12px; padding: 9px 12px; border-radius: 8px; background: var(--panel); box-shadow: 0 2px 12px var(--shadow); }
</style>
