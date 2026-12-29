# Web version

ZDS Studio in a browser, as a page on GitHub Pages. Everything runs on the user's own
computer: no server sees any data, unless the person uses the assistant. Chosen on 28 December 2026: the same app
in two versions, not a separate one.

## Steps

| Step | What | State |
|---|---|---|
| 1 | Open a demo or an own map, design zones, see them, export them | Published on 29 December 2026 |
| 2 | The rest of the Design tab: number of zones, border certainty, studies, projects kept by the browser | Works in Edge, not yet published |
| 3 | Migration | Works in Edge, not yet published |
| 4 | Assistant, with OpenRouter first | Works in Edge with a pretended OpenRouter, not yet published |
| 5 | Several processor cores, if needed | Not started |

## How it works

- **Engine.** `crates/zds-web` is the same engine compiled to WebAssembly for WASI
  (`wasm32-wasip1`). That target has ordinary files, so SQLite, shapefiles, GeoPackage,
  GeoParquet and Excel work with the same code as on the desktop.
- **Commands.** `crates/zds-commands` holds what the window can ask. The desktop app and
  the page both send a name and JSON to its `call`.
- **Files.** They live in memory (`app/src/web/files.ts`), on top of
  [browser_wasi_shim](https://github.com/bjorn3/browser_wasi_shim). A chosen file is copied
  there, and what the user saves comes back as a download.
- **Kept projects.** After each command that changes the project, the worker writes the whole
  file to IndexedDB (`app/src/web/store.ts`), so closing the page loses nothing. Changes that
  come while it writes are stored together afterwards. If the browser refuses, for example
  because its storage is full, the window says so, and the browser asks before the page is
  closed. A lock keeps two tabs from changing the same project. Demos are kept once changed.
- **Worker.** The engine runs beside the page (`app/src/web/worker.ts`). It cannot hear
  anything while it works, so Cancel ends it and starts another with the copy of the project
  that was taken just before.
- **Window.** The same Svelte code. `$platform` is `src/platform/desktop.ts` or `web.ts`.
- **Privacy.** The page's security policy only allows connections to its own server and to
  OpenFreeMap for street maps, and for the assistant to OpenRouter, Nomis and the map
  service of the ONS. The worker has its own list (`app/src/web/outside.ts`), since the
  policy of a page does not hold for its workers.

## Assistant

The tools, the prompt and the conversation are those of the desktop (`crates/zds-agent`),
in the same engine. What a browser cannot do is done in another way there:

- **No threads.** An answer is worked out in steps. The worker calls `talk_on` whenever
  something came: a part of an answer, a decision, a wish to stop. A tool runs in one go.
- **Requests.** The worker sends those to the model and passes on the parts as they come.
  Tools wait for data services with a synchronous request, which only workers may make.
- **Offers.** A tool cannot wait for the person. It ends, and runs again after the decision;
  only the very same offer then counts as accepted.
- **Stop.** During a long tool the worker hears nothing. The page then ends it after a
  second and starts another, with the project and the conversation as they were before the
  tool. So the page keeps the conversation, and gives it back with each message.
- **Key.** Only in the memory of the page. If the person ticks it, also in the browser's
  local storage, where any script of the same address could read it; the page loads none
  from elsewhere.
- **Moves between districts.** `www.ons.gov.uk` does not let other web pages read its files
  (checked on 29 December 2026; Nomis, the ONS map service and OpenRouter do). So the page
  brings a copy, `app/web-data/ONS_moves_2025.xlsx`, and the card says so in a tooltip. When
  the address in `data/offer.rs` changes, get the new file from it too, and change the date there.
- **Left out.** Tools that read files of the person, and services other than OpenRouter.

## Guide

*Help* opens the guide as a web page (`guide/`), with contents, search and both themes. It is
made from the same words and pictures as the Word manual, by `docs/manual/web.py`, so its
sections, figures and tables have the same numbers. The PDF is linked from it.

## Site

`site/` is the presentation page for zonedesignsystems.com. `node site/build.mjs` puts it
together in `site/dist` with the web version (`/app/`) and the guide (`/app/guide/`).

- `data.py` makes `data.json` with the engine and the demos: zonings of the UK districts
  at random, for equal population and for moves kept inside, and the correlation of
  disability with unemployment in England over sets of zones of seven sizes. The share
  of moves that chance alone would keep is the one that the app gives.
- The Windows setup comes from the release `v<version>` of the GitHub repository, with
  dots for the spaces in its name. The release has to exist before the site is published.
- The page loads nothing from other servers. Its font, Overpass, is kept with it (SIL
  Open Font License; from the npm package @fontsource-variable/overpass 6.0.1).

## Limits

| | Most | Why |
|---|---|---|
| Areas | 35,672 | LSOAs of England and Wales, Census 2021 |
| Zones | 7,264 | MSOAs of England and Wales, Census 2021 |

They are in `crates/zds-web/src/lib.rs`, checked by the engine and explained in the window.
The desktop app has none.

Time decides less than one might think, because it depends more on the goals than on the
number of zones. Measured on 28 December 2026 for 33,755 areas with the usual settings, in
Node 24 with one core (Intel i9-13900K, up to four measurements at once):

| Zones | One goal, each start | Two goals, each start |
|---|---|---|
| 10 | 1.8 s | |
| 100 | 0.4 s | 15.0 s |
| 1,000 | 0.5 s | 6.6 s |
| 3,000 | 2.2 s | 8.6 s |
| 6,000 | 1.1 s | |
| 7,264 | 2.8 s | 10.8 s |

A design has 20 starts for such a map, so one goal takes up to about a minute and two goals
two to five minutes. The goals were equal totals, and equal totals with similar rates.

## Differences from the desktop

- One processor core, and no graphics card.
- Slowest: how certain borders are. On 406 districts it took 69 s in one case and 31 s in
  another. Finding the number of zones for all of England and designing them took just under
  4 minutes (one goal, similar values, in Edge).
- Sines and cosines can differ in the 16th digit. Scores and zones are the same.

## Tests

`npm run test:web` gives 56 commands to both engines, and compares every answer and 23
exported files. GeoPackages are compared by size, since SQLite writes times into them. The
page itself was tried in Edge only, under a sub-path as on GitHub Pages: Firefox, Safari and
phones are still to be tried.

One lesson: SQLite found no folder for its temporary files, which it needs for large
removals, so removing flows failed in 0.14.1 online. It now keeps them in memory
(`SQLITE_TEMP_STORE=3`, in `app/scripts/engine.mjs`).

Another: the list of coordinate systems was one function of 370 kB, and compiling it used
up the memory of V8, the engine of Chrome and Edge. It is now a table made by
`crates/zds-core/build.rs`.

## Building

```
rustup target add wasm32-wasip1     # and install clang
WASI_SYSROOT=<folder>               # wasi-sysroot from the wasi-sdk releases
cd app
npm run engine                      # "npm run engine -- quick" while developing
npm run test:web
npm run build:web                   # the page, in app/dist-web
npm run preview:web
```

`.github/workflows/web.yml` does the same and publishes, only when started by hand.

The page is 52 MB with demos and manual. A first visit downloads about 5 MB (if the server
compresses, as GitHub Pages does for many kinds of file), the England demo 18 MB and the UK
demo 7 MB.

## Sources

- [GitHub Pages limits](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits): 1 GB for a site, about 100 GB a month
- [wasi-sdk](https://github.com/WebAssembly/wasi-sdk): the C library for SQLite and zstd
- [browser_wasi_shim](https://github.com/bjorn3/browser_wasi_shim), MIT or Apache 2.0
- [fflate](https://github.com/101arrowz/fflate), MIT: reads and writes .zip files
