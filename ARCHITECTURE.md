# Technical architecture

How ZDS Studio is built, and the tools and libraries it uses, as of version 0.16.0.
The [user manual](docs/ZDS_Studio_User_Manual.pdf) explains how to use the program, and
[docs/methods.md](docs/methods.md) the methods behind it.

The diagrams are written in [Mermaid](https://mermaid.js.org). GitHub draws them; some
editors need an extension.

## Overview

ZDS Studio groups small areas into contiguous zones. It has five parts:

- **Engine** (`zds-core`): a Rust library that does all the work.
- **Command line** (`zds`): a thin layer over the engine.
- **Desktop app**: a Svelte window inside a Tauri program, which calls the engine directly.
- **Agent tools** (`zds-agent`): the same work as tools for AI programs, over MCP, and for the assistant in the app.
- **Online version** (`zds-web`): the same window and the same engine, compiled to WebAssembly, in a browser.

Everything runs on the user's computer, also in the online version. There is no server of ours
and no account. Apart from loading the online version itself, the internet is used only by the
optional street map and the optional assistant.

```mermaid
flowchart TB
  subgraph desktop["Desktop app (one program)"]
    ui["Window<br/>Svelte, TypeScript, MapLibre GL"]
    bridge["Commands<br/>Rust, Tauri"]
    ui <-->|"Tauri IPC, JSON"| bridge
  end
  cli["Command line: zds<br/>Rust, clap"]
  ai["AI programs<br/>Claude, Codex, LM Studio"] -.->|"optional, MCP"| agent["Agent tools: zds-agent<br/>Rust, rmcp"]

  subgraph core["Engine: zds-core (Rust)"]
    direction LR
    input["Read maps<br/>and tables"]
    contiguity["Contiguity"]
    search["Search and<br/>number of zones"]
    store["Project file"]
    output["Exports"]
  end

  bridge -->|assistant| agent
  agent -.->|"after approval"| data["ONS and Nomis<br/>public data"]
  agent -.->|optional| models["Model<br/>online, or on this computer"]
  bridge --> core
  cli --> core
  agent --> core

  sources[/"Shapefile, GeoJSON, GeoParquet,<br/>CSV, Excel"/] --> input
  search --- cpu["CPU threads<br/>Rayon"]
  search -.->|optional| gpu["Graphics card<br/>wgpu, WGSL"]
  store <--> project[("Project .gpkg<br/>GeoPackage, SQLite")]
  output --> files[/"GeoPackage, shapefile,<br/>GeoParquet, CSV"/]
  project -.->|"map layers"| gis["GIS programs"]
  tiles["OpenFreeMap<br/>street map"] -.->|"optional, internet"| ui
```

In the online version the same window talks to the same engine, inside one browser page:

```mermaid
flowchart LR
  subgraph browser["Browser page"]
    window["Window<br/>the same Svelte code"]
    subgraph worker["Web worker"]
      web["Engine: zds-web<br/>WebAssembly, WASI"]
      memory[("Files in memory")]
      web <--> memory
    end
    kept[("Kept projects<br/>IndexedDB")]
    window <-->|"messages, JSON"| web
    memory <--> kept
  end
  pages["GitHub Pages<br/>page, engine, demos, guide"] --> window
  window -.->|"optional"| tiles["OpenFreeMap"]
  web -.->|"assistant"| router["OpenRouter<br/>and the model's company"]
  web -.->|"after approval"| data["ONS and Nomis"]
```

## Repository

| Path | Contents |
|---|---|
| `crates/zds-core` | Engine, with its tests in `tests` |
| `crates/zds-cli` | The `zds` command |
| `crates/zds-commands` | What the window can ask the engine, by name and JSON. The desktop app and the online version share it |
| `crates/zds-web` | The engine and the assistant for a browser |
| `crates/zds-agent` | Tools for AI agents and the MCP server, which `zds mcp` and `zds-studio mcp` start. With the feature `chat`, which only the app and the online version use: conversations with a model (`chat`), and finding and downloading public data (`data`) |
| `app/src` | The window: Svelte components and `lib/api.ts`, the typed list of commands. `platform` holds what differs between desktop and browser, and `web` the worker, its files and kept projects |
| `app/src-tauri` | The desktop program: commands, permissions and installer settings |
| `demo` | England LSOA 2021 map, and UK districts with migration flows, included in the installers |
| `app/web-data` | Public data that come with the online version |
| `app/scripts`, `app/tests` | Building the web engine, and comparing it with the desktop's |
| `docs` | User manual (Word, and the PDF that *Help* opens, included in the installers), how it is made, the command line, the methods, and the web version |
| `site` | The presentation page at zonedesignsystems.com |

The five crates and the desktop program form one Cargo workspace and share a version number. Plain
`cargo build` and `cargo test` leave out the desktop app, because it needs its web files
built first, and `zds-web`, which is only for browsers.

## Engine

| Module | Responsibility |
|---|---|
| `layer`, `table`, `geojson`, `excel` | Read shapefiles, GeoJSON, GeoParquet, CSV and Excel; join tables by key |
| `geometry`, `crs` | Polygon shapes, their binary forms (WKB, GeoPackage), and coordinate systems |
| `contiguity`, `graph` | Find which areas touch and for how long; link islands; store the graph |
| `flows` | Migration flows: read lists and square tables, report what they hold, keep them in the project |
| `indicators` | Migration indicators and distances of moves, for areas or zones |
| `migration` | Indicators and flows of a project's areas or of any of its zonings, and saving them |
| `interaction` | Doubly constrained model of flows and distance, after ASPIC by Prof John Stillwell |
| `scales` | Indicators and distance decay over many zonings, by number of zones |
| `links` | Links edited by hand: change, keep, save to a file and load |
| `spec` | The full description of a design, saved as JSON with every run |
| `objective` | Scores for equal totals, similar values, rates and mixtures |
| `partition` | An assignment of areas to zones, and the checks that keep zones whole |
| `search` | Starts, moves, merging and simulated annealing |
| `exact` | Solves small groups of neighbouring zones exactly |
| `codes` | Gives each zoning a code, to recognise the same zones found twice |
| `zonings` | Counts, lists and draws all possible zonings of a small map |
| `study` | Statistics over all of them |
| `certainty`, `borders` | How many good zonings have each border: counted by a study, or estimated by random walks |
| `minimum` | Keeps every zone at or above the fewest areas allowed |
| `gpu`, `gpu.wgsl` | The same search for many starts at once on a graphics card |
| `explore` | Tries a range of zone numbers and suggests one |
| `project`, `study_store`, `geopackage` | The project file |
| `size` | Roughly how much results add to it |
| `share` | Full copies of a project, and lite ones without source data |
| `dissolve`, `export` | Merge areas into zone shapes; write files |
| `display` | Prepares the map and zone colours for the screen; never affects results |

### A design from start to finish

```mermaid
flowchart TB
  settings["Goals and settings"] --> graph1["Contiguity graph<br/>built once, then reused"]
  graph1 --> scale["Scale the goals<br/>average of 10 random zonings,<br/>and with several goals the best of each alone"]
  scale --> starts{"Each start"}
  starts -->|even| grow["Grow random zones"]
  starts -->|odd| merge["Merge many small zones"]
  grow --> repair["Mend zones below<br/>the fewest areas"]
  merge --> repair
  repair --> moves["Move single areas<br/>while the score improves"]
  moves --> anneal["Anneal the best fifth,<br/>32 at most (can be turned off)"]
  anneal --> exact["Solve small groups of zones<br/>exactly in the same starts<br/>(can be turned off)"]
  exact --> rank["Rank all results,<br/>check the best"]
  rank --> save[("Save every result<br/>in one transaction")]
```

This is the route on the CPU. On the graphics card the order differs a little, as described
below.

**Contiguity.** Borders are matched first by identical segments. Those left over are matched by
overlap, using an R-tree, so neighbours digitised with different corners are still found. The
graph is kept in compressed sparse row form. Links edited by hand are part of the settings, so
each run records them: added links come first, then automatic links to islands that are still
separate, and last the removals. The project stores the graph of borders once, and an edited
graph only when a design uses it.

**Scoring.** Every goal but one depends on a zone only through sums over its areas. The effect of
moving an area on the score is therefore found in constant time, whatever the size of the zone. The exception is keeping moves inside
zones. Its score is the moves between zones plus, for each zone, those out of it times those into it. The second part is again made of sums. The first works like
the length of borders, but between any two areas, so it is kept as a graph of its own and takes time in proportion to the areas that one has moves with.

**Parallel work.** Starts are independent and run on all CPU threads. Each has its own stream
of random numbers (ChaCha8), so on the CPU the same version, data and settings give the same
zones however the threads are scheduled.

**Exact groups.** A group is a few neighbouring zones with at most 24 areas, held as bits of one number. Zones are
built one at a time, each around the first area still free, so every division is met once. Branches are dropped
when a lower bound shows that they cannot win. Limits count steps, not time, so results do not depend on the
computer's speed.

**Graphics card.** This is optional and off by default. It works for one goal: similar values, or
rates without chi-square. A single search changes one thing at a time, which suits a CPU, so the card
uses a different method:

- Many areas that do not touch move in the same step, and many small zones merge in the same
  round.
- Sums are kept as whole numbers, so adding them in any order gives the same total.
- The CPU makes the last merges, mends zones that are too small, continues the best eighth of the
  results (at least four), does the annealing and the exact groups, and works out all scores in 64 bits.
- Zones differ from the CPU's, and may differ between cards. Each run records the card used.

**Number of zones.** The engine tries about 20 numbers across a range, then up to 8 more near the
best. For goals that are statistical models it repeats the search on maps with shuffled values,
corrects BIC or AIC for luck, and fits a smooth curve to suggest a number and a range. This
always runs on the CPU without annealing, because both the card and annealing distorted the
suggestion in trials.

## Desktop app

The window never reads files or computes zones. Its 42 commands for the engine are
listed in `app/src/lib/api.ts` and implemented in `crates/zds-commands`, which the online version shares. A few more, for
progress, the manual and the assistant, are in `app/src-tauri` and, for browsers, in `app/src/platform/web.ts`.

- **Open project.** The Rust side holds one open project and its map in memory behind a lock.
- **Long tasks.** Commands that may take time run off the main thread, so the window stays responsive.
  During a search the window asks for progress every 150 ms and can cancel. A cancelled run
  saves no results.
- **Map.** The engine converts coordinates to longitude and latitude and sends GeoJSON once. MapLibre
  draws it with WebGL. Showing another result changes only the colours, not the shapes.
- **Curve.** The chart of zone numbers is drawn as SVG by our own component, with no chart library.
- **Preferences.** Theme, street map on or off, and recent projects are kept in the window's local
  storage. Everything else is in the project file.

| Component | Purpose |
|---|---|
| `App.svelte` | First screen, layout and state |
| `NewProject`, `AddFields` | Import a map; add fields from a map or CSV |
| `Design`, `Criteria`, `Curve` | Goals, settings, and choosing the number of zones |
| `MapView`, `Results`, `Export` | Map, results of each run, and saving to a file |
| `StudyView`, `BorderPanel`, `Links` | Studies of all zonings, how certain borders are, and links edited on the map |
| `AddFlows`, `MigrationPanel`, `DistanceModel`, `ScaleEffects` | Migration flows, indicators, the model of distance, and the effect of the zones |
| `Assistant`, `AssistantSettings`, `CensusList` | The conversation, the choice of model, and census variables to tick |
| `KeptProjects` | Projects that the browser keeps (online version only) |
| `CopyProject` | Exporting the whole project, full or lite |

## Online version

[docs/web-design.md](docs/web-design.md) has the details, the limits and the tests. In short:

- **Same code.** `zds-web` compiles the engine, the commands and the agent tools for `wasm32-wasip1`, a target with
  ordinary files. So SQLite, shapefiles and the other formats work as on the desktop. `$platform` stands for
  `desktop.ts` or `web.ts`, chosen when the window is built.
- **Several cores.** The same code is also built for `wasm32-wasip1-threads`. If the browser lets workers share
  memory, up to 8 helper workers run the threads of Rayon; otherwise the engine without threads is used. A service
  worker (`isolate.js`) adds the headers that this needs. See `docs/web-design.md`.
- **Worker.** The engine runs beside the page, without a graphics card. It hears nothing while it
  works, so Cancel ends the worker and starts another with the copy of the project taken just before.
- **Files.** They live in memory. Chosen files are copied there, and saved ones arrive as downloads.
- **Kept projects.** After each change the whole project is written to IndexedDB. A lock keeps two tabs from changing the
  same project.
- **Limits.** 35,672 areas and 7,264 zones.
- **Publishing.** A GitHub workflow, started by hand, builds the site, the app and the guide, and puts them on GitHub Pages.

## Project file

A project is one GeoPackage, which is an SQLite database. It holds the map, imported fields,
settings and every result.

```mermaid
erDiagram
  areas ||--o{ zds_zoning : "fid = area"
  areas ||--o{ zds_contiguity_edge : "fid = area_a, area_b"
  zds_source ||--o{ zds_field : "supplied"
  zds_contiguity ||--o{ zds_contiguity_edge : "contains"
  zds_contiguity ||--o{ zds_run : "used by"
  zds_scenario ||--o{ zds_run : "run as"
  zds_scenario ||--o{ zds_exploration : "explored in"
  zds_exploration ||--o{ zds_exploration_point : "contains"
  zds_scenario ||--o{ zds_study : "studied in"
  zds_study ||--o{ zds_study_spread : "summed up by"
  zds_study ||--|{ zds_study_zoning : "kept"
  zds_study ||--o{ zds_study_good : "counts good zonings"
  zds_study_good ||--o{ zds_study_border : "have borders"
  zds_study_zoning ||--|{ zds_study_zone : "assigns"
  zds_run ||--|{ zds_solution : "produced"
  zds_solution ||--|{ zds_criterion_score : "scored by"
  zds_run ||--o{ zds_criterion_alone : "compared with"
  zds_solution ||--|{ zds_zoning : "assigns"
  zds_solution ||--o| zds_zoning_code : "identified by"
  zds_flow_set ||--o{ zds_flow : "contains"
  zds_flow_set ||--o{ zds_scale : "compared in"
  zds_scale ||--|{ zds_scale_indicator : "measures"
  zds_scale_indicator ||--|{ zds_scale_summary : "summed up by"
  zds_scale_indicator ||--o{ zds_scale_value : "has"

  areas {
    INTEGER fid PK
    MULTIPOLYGON geom
    TEXT area_id UK
    ANY imported_fields
  }
  zds_run {
    INTEGER id PK
    INTEGER scenario_id FK
    INTEGER contiguity_id FK
    TEXT settings
    TEXT app_version
  }
  zds_solution {
    INTEGER run_id PK
    INTEGER rank PK
    REAL score
    REAL border_length
  }
  zds_zoning {
    INTEGER run_id PK
    INTEGER rank PK
    INTEGER area PK
    INTEGER zone
  }
  zds_zoning_code {
    INTEGER run_id PK
    INTEGER rank PK
    TEXT code
  }
```

Only the main columns are shown. The full definitions are in `project.sql` and `project.rs`. One
more table, `zds_meta`, holds the file format number.

- **Results.** `zds_zoning` has one row for each area in each result. `rank` 1 is the best
  result of a run, and zones are numbered from 1.
- **Comparisons of scales.** `zds_scale_value` has the value of each migration indicator for each zoning compared, by
  number of zones and number of the zoning. `zds_scale_summary` sums them up for each number of zones, and `zds_scale_indicator` has
  names, units and the value of the areas themselves. Random zonings are not stored; `Project::scale_zoning` makes any of them again.
- **Studies.** `zds_study_zoning` has one row of statistics for each zoning kept, and `zds_study_zone` one row for
  each of its areas. `kept` says why it is there: `best`, `random`, or `lowest` or `highest` and a statistic.
  `zds_study_spread` sums up each statistic over all zonings visited. The best and the extremes are map layers, such as `zones_study_1_best`.
  `zds_study_good` has the number of zonings at most 1 to 20 percent worse than the best, and `zds_study_border` the share
  of them that separates each pair of neighbours. Estimates for runs are not stored; the same run gives the same again.
  Studies of several numbers of zones made together have the same `series`, the id of the first. The next study adds
  the columns that projects from version 0.8.0 lack: `series`, `pearson_weighted` and `slope_weighted`.
- **Codes.** Results with equal `code` have the very same zones, also in different runs. The code is
  made from the area ids alone, so zone numbers do not affect it. Runs made before codes have none.
- **Lite copies.** `zds_meta` has the key `lite`, `areas` has only shapes and codes, and `zds_zone_total` may hold totals
  for the zones of one result. Migration flows stay.
- **Map layers.** Every result is also a view that joins `zds_zoning` to `areas`: `zones_run_1`,
  `zones_run_1_rank_2` and so on. Views copy no data.
- **Indexes.** The primary key `(run_id, rank, area)` finds a result quickly. An R-tree on `areas`
  speeds up drawing in GIS programs, and the result layers use it too.
- **History.** Each run keeps its own copy of its settings, so editing a scenario does not change
  the record of earlier results.
- **Safety.** Results are saved in one transaction, so a failure leaves no partial run. Source
  files are copied in and never changed; their SHA-256 fingerprints show if one changes later.

### All zonings of a small map

`zonings` takes the areas in an order that keeps the edge between those taken and those to come short. What
matters for the rest is only which zones reach the edge, which are known to be different, their sizes up to the
minimum, and how many are finished. Situations that agree in these are one state, so all zonings are the paths
through a graph of some thousands to millions of states.

```mermaid
flowchart LR
  sweep["Sweep across the map<br/>and build the states"] --> ways["From the end, count the<br/>ways on from each state"]
  ways --> count["Total count"]
  count -->|"up to a billion"| visit["Visit every path<br/>on all processors"]
  count -->|more| draw["Draw paths at random,<br/>all with equal chances"]
  visit --> stats["Statistics, spreads,<br/>best and extremes"]
  draw --> stats
  draw --> prove["Try to prove the best<br/>with the exact solver"]
```

No zoning is stored on the way: each has a number, and the number leads back to its zones.

## Assistant and Design panel

Both work on the engine's own `Spec`. The window sends the panel's settings with each message. The model is told of them, and of
what differs from the design on the map (`panel.rs`). What it leaves out of a design is taken from the panel, finer choices
included that the tools do not offer. After a run, a study or a search for the number of zones, the window loads the settings into the
panel, unless the person changed something there in the meantime.

The Migration panel is linked in the same way: the window sends its flows and fewest movers, the tools use them where nothing else
is said, and each `measure_migration` sends back a `Sight` (flows, areas or zones of a run, indicator) that the window shows.

Public data are matched by GSS codes. Districts with the codes used until 2010 are translated with the ONS list of December 2011,
and ten districts that were recoded later match under either code.

### On the desktop and in a browser

The tools, the prompt, the guide and the conversation loop are the same code. What a browser lacks is replaced in `zds-agent`
where it is compiled for one:

| | Desktop | Browser |
|---|---|---|
| Models | LM Studio, Ollama, Claude, OpenAI, Gemini, OpenRouter, others | OpenRouter |
| A tool runs | In a thread of its own | In the worker, one at a time |
| Requests (`chat/http.rs`, `data/web.rs`) | `reqwest` | Sent by the worker (`host.rs`, `app/src/web/outside.ts`) |
| Waiting for a decision on a download | The tool waits | The tool ends, and runs again after the decision |
| Stop during a long tool | The tool is told to stop | The worker is ended; project and conversation go back to before the tool |
| The conversation is kept by | The desktop program | The page, which gives it back with each message |
| ONS file of moves between districts | From the ONS | A copy that comes with the page (`app/web-data`), since the ONS website does not let other web pages read it |
| Left out | | Reading the person's files |

```mermaid
sequenceDiagram
  actor Person
  participant Page
  participant Worker as Worker (engine)
  participant Model as OpenRouter
  participant Data as ONS and Nomis
  Person->>Page: message
  Page->>Worker: message, panels, conversation, key
  Worker->>Model: conversation and tools
  Model-->>Worker: wants to get data
  Worker->>Data: what is there?
  Worker-->>Page: offer
  Person->>Page: accepts
  Page->>Worker: decision
  Worker->>Data: download
  Worker-->>Page: project made, shown on the map
  Worker->>Model: what came of it
  Model-->>Page: answer, part by part through the worker
```

## Tools and libraries

Versions are those locked in `Cargo.lock` and `app/package-lock.json`.

### Engine and command line

| Library | Version | Used for |
|---|---|---|
| rusqlite | 0.44.0 | SQLite project files; SQLite 3.55.0 is built in |
| shapefile | 0.9.0 | Reading and writing shapefiles |
| parquet, arrow-array, arrow-cast, arrow-schema | 60.2.0 | GeoParquet |
| csv | 1.4.0 | CSV tables |
| calamine | 0.41.0 | Excel and OpenDocument tables |
| rmcp | 3.17.0 | Model Context Protocol, for AI programs |
| schemars | 1.2.3 | Descriptions of what each agent tool takes |
| tokio | 1.55.0 | Waiting for messages of AI programs, and the assistant's conversation |
| dirs | 6.0.0 | The documents folder |
| reqwest | 0.13.5 | Requests to data services and to models that speak like OpenAI (desktop app only) |
| url | 2.5.9 | Checking and building web addresses (assistant only) |
| anthropic | 0.5.0 | Anthropic's own library, for Claude (desktop app only) |
| keyring | 4.2.0 | Keys of AI services in the key store of the operating system (desktop app only) |
| encoding_rs | 0.8.44 | Text encodings of shapefiles |
| crs-definitions | 0.6.0 | Definitions of EPSG coordinate systems |
| proj4rs | 0.3.1 | Converting coordinates for the screen |
| rstar | 0.14.0 | R-tree used to find neighbours |
| i_overlay | 9.4.0 | Merging area shapes into zones |
| rayon | 1.12.0 | Parallel work on the CPU |
| wgpu | 31.0.1 | Computing on the graphics card |
| bytemuck, pollster | 1.25.2, 1.0.3 | Passing data to the card, and waiting for it to be found and opened |
| rand, rand_chacha | 0.10.5, 0.10.1 | Repeatable random numbers |
| serde, serde_json | 1.0.230, 1.0.157 | Settings as JSON |
| sha2 | 0.11.3 | Fingerprints of source files |
| thiserror | 2.0.21 | Error messages in the engine |
| clap | 4.6.10 | Command-line options |
| anyhow | 1.0.105 | Error messages in the command line |
| tempfile | 3.27.0 | Temporary files in tests |
| rust_xlsxwriter | 0.107.0 | Excel files for tests |

### Window, desktop and online

| Library | Version | Used for |
|---|---|---|
| Tauri (`tauri`, `tauri-build`) | 2.13.1, 2.8.1 | Desktop window, commands and installers |
| Tauri dialog plugin | 2.9.0 | Windows for choosing files |
| Tauri opener plugin | 2.7.3 | Opening the manual and the pages of data sources |
| browser_wasi_shim | 0.4.2 | Files in memory for the engine (online version) |
| fflate | 0.8.4 | Zip files (online version) |
| Svelte | 5.63.0 | User interface |
| TypeScript | 6.0.3 | Typed code for the window |
| MapLibre GL JS | 6.23.1 | Interactive map |
| Vite, with its Svelte plugin | 8.4.5, 7.4.0 | Building the web files |
| svelte-check | 4.8.2 | Type checking |

Tauri uses the web view of the operating system (WebView2 on Windows) instead of shipping a
browser, which keeps the installers small.

### Languages, services and data

| Item | Used for |
|---|---|
| Rust, 2024 edition (built with 1.94.1) | Engine, command line and desktop program |
| Node.js (built with 24.14.0) and npm | Building the window |
| clang and wasi-sysroot 35 | Compiling the C parts, such as SQLite, for the browser |
| GitHub Pages | The website, the online version and the guide |
| WGSL | Programs that run on the graphics card |
| OpenFreeMap | Street map, optional |
| ONS Census 2021 and LSOA boundaries | Demo |
| ONS Open Geography, Nomis, ONS internal migration tables | Data that the assistant finds |

## Security and privacy

- The window may use file dialogs, set its theme and call the app's own commands. Tauri's permissions
  give it no general access to files or programs.
- A content security policy limits internet requests of the window to OpenFreeMap. Its servers can see which
  area is on screen. With "Street map" off and without the assistant, the app makes no internet requests.
  Online, the page may also reach its own server, OpenRouter, Nomis and the map service of the ONS. The worker has its own list of
  addresses, because the policy of a page does not hold for its workers.
- The assistant's tools reach only the fixed addresses of the ONS and Nomis, never one that a model wrote. Downloads wait
  inside the engine for the person's click on the card. A model has no tool that could answer for them, and each offer counts once.
- Keys of AI services are kept in the key store of the operating system, one for each address. They are never written to a file, a
  project or the window, and never sent without encryption, except to a model on this computer.
- Online, the key is only in the memory of the page, unless the person ticks *Keep the key in this browser*. It is then in the browser's
  local storage, where others who use the browser could find it.
- Online, kept projects can be opened by anyone who uses the same browser on that computer.
- An AI program can write only in one folder, never replaces a file, and only reads projects kept elsewhere.
  It starts ZDS Studio itself, so no port is open. What it reads goes to its own model, which may be in the cloud.
- A project contains the source data, so take care when sharing one.

## Build and test

```
cargo test                  # engine tests
cargo build --release       # target/release/zds
cd app
npm install
npm run check               # type checking
npm run tauri build         # app and installers, in target/release/bundle
```

The online version is built and compared with the desktop engine by:

```
cd app
npm run engine              # needs clang, wasi-sysroot and the targets wasm32-wasip1 and wasm32-wasip1-threads
npm run test:web            # 56 commands to both engines, all answers and 23 files compared
npm run build:web           # the page, in app/dist-web
```

On Windows `npm run tauri build` makes an NSIS `.exe` and an MSI installer. They are not signed. The code is written
for Windows, macOS and Linux, but only Windows has been tested.

The tests cover goals, contiguity, search, minimum zone size, number of zones, graphics card,
project files, exports and display. Tests that drive the app window are not in the repository.

### The guide

`crates/zds-agent/skills/zds-studio` holds a skill in the open [Agent Skills](https://agentskills.io/specification) format, with a page
for each of 6 jobs and 16 methods. A method is explained once, and jobs name those they always need and those for special cases. The
program holds the pages itself. The tool `read_guide` gives a job together with its usual methods, to the assistant and over MCP. If the
person chooses one under *Task topic* in the window, its pages go to the model with the next message. A test fails if a goal, a tool or a setting is not
explained, or if no job uses a method. Programs that read skills can also use a copy of the folder.

### How well a model does

`cargo run --release -p zds-agent --features chat --example ask_model -- OUT` asks the model that is loaded in LM Studio 46 questions,
as people would ask them, and checks the data, settings and answers. It works in the folder OUT, and agrees to downloads from the
ONS services by itself. Models vary from one time to the next, so ask each question at least three times (`OUT "" 3`). Records of all
conversations are kept in OUT.

Results of 2026-12-28 for the first 28 questions, before the guide, each three times, both models as Q4_K_M in LM Studio on a computer with an RTX 5080 (16 GB):

| Model | Right | Median time | Longest |
|---|---|---|---|
| Qwen4 35B (`qwen/qwen4-35b-a3b`) | 83 of 84 | 11 s | 43 s |
| Qwen3.5 9B (`qwen/qwen3.5-9b`) | 64 of 84 | 27 s | 98 s |

The other 18 questions need finer methods: several goals, certainty of borders, proof, chance, scale and what to write in a paper.
Qwen4 35B with the same tools, with and without the guide:

| Questions, three times each | Without the guide | With it |
|---|---|---|
| 18 harder ones | 37 of 54 | 53 of 54 |
| 28 earlier ones | 83 of 84 | 82 of 84 |

Without the guide, two of the harder questions were asked again after their checks were corrected; the first count was 32. The 83 of 84
is from version 0.13.1. With the guide, half of the answers to the earlier questions took over 15 s, not 11 s. Qwen3.5 9B was not
tried with the guide.

The questions were also used to improve the tools and the guide, mostly with Qwen4, so other questions may go less well.

## Main technical choices

| Choice | Reason |
|---|---|
| Engine separate from the app | The app and command line give the same results, and the engine can be tested alone |
| Tauri | The Rust engine is called directly, and installers stay small |
| GeoPackage for projects | One file holds everything, and GIS programs and SQL can read it |
| One engine for desktop and browser | The online version gives the same zones, and every method is written once |
| Every result kept as rows | Any result can be joined to the map and drawn by zone |
| CPU by default | It is quick enough for most work; the card pays off with large maps and many starts |
| wgpu | One GPU program for NVIDIA, AMD, Intel and Apple cards, with no separate toolkit to install |
