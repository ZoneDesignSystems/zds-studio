# Command line and project files

The `zds` program does what the app does, for scripts and large jobs. Build it with
`cargo build --release`; it is then in `target/release`. The [methods](methods.md) have a page
of their own.

## Using the command line

A project is one `.gpkg` file that holds the map, joined data, settings and every
result:

```
zds project new study.gpkg --map map.shp --id CODE --fields POP,LLTI
zds project join study.gpkg deaths.csv --key CODE --fields DEATHS
zds project run study.gpkg --name "equal population" --zones 40 --equal POP
zds project info study.gpkg
zds project export study.gpkg --run 1 -o areas.csv
zds project export study.gpkg --run 1 --merged -o zones.gpkg
zds project copy study.gpkg --full copy.gpkg --lite copy_lite.gpkg --totals 1
```

Or work straight from a map file:

```
zds info map.shp
zds contiguity map.shp --id CODE -o contiguity.csv
zds zone map.shp --id CODE --zones 40 --equal POP -o zones.csv
```

Maps can be shapefiles or GeoParquet (WKB geometry); tables can be CSV. `project join`
also takes fields from a map file, including the project's own. If a shapefile's text
is unreadable, give its encoding, such as `--encoding windows-1253`.

Say what the zones should achieve with any mix of these, each as often as needed:

| Option | Zones have |
|---|---|
| `--equal POP` | equal totals of a field |
| `--similar INCOME`, `--similar SICK/POP` | areas with similar values, divided by another field if given |
| `--similar-log INCOME` | the same on a logarithmic scale, for fields with a few very large values |
| `--rate DEATHS/POP` | areas with similar rates, allowing for chance in counts of cases |
| `--keep-moves 2010` | people who move staying in the zone, for flows in a project (`zds project run`) |

Add `=WEIGHT` to make some count for more, as in
`--equal POP=50 --similar SICK/POP=25 --rate DEATHS/POP=25`. Only the proportions
matter, and equal weights are the default. Field names containing `/` or `=` need the
desktop app.

- `--compactness` favours short zone borders; 0 (the default) ignores shape and 1
  gives shape as much weight as all the criteria together.
- `--auto`, in place of `--zones`, tries a range of zone numbers (`--from`, `--to`)
  and uses the best by `--measure bic` or `aic`. It needs exactly one `--similar`,
  `--similar-log` or `--rate`; other goals get a list of scores to choose from.
- `--link-islands` joins each separate piece of the map to its nearest neighbour.
- `--link A B` makes two areas neighbours and `--unlink A B` stops them from being so, by their
  ids. Both can be repeated. Without them, a project's designs use the links edited in the app.
  Without it, no zone can span separate pieces.
- `--min-areas 5` sets the fewest areas in a zone. It is 3 if left out, which keeps out tiny
  zones made of one or two unusual areas; 1 sets no limit.
- `--contiguity queen` also counts units that touch only at a corner.

Every run records its seed, settings and program version, so the same version,
data and settings give the same zones. `zds zone` writes them to a `.json` file
beside the CSV.

### Graphics card

The CPU does the search unless you ask for the graphics card, with "Use graphics card" in
the app or `--gpu`. The switch appears when there is a separate graphics card, or an Apple
one. It works for one goal, of similar values or of rates without chi-square.

- It pays off on large maps with many starts. On the 33,755-area demo, a search with
  1,000 starts took 2.6 seconds on an RTX 5080 and 3.7 on a 32-thread i9-13900K. The first use
  after opening the program takes about a second longer.
- Zones differ from the CPU's, and may differ between cards. The CPU finishes the best
  ones, works out every score and checks that every zone is whole. Each run records the
  card used.
- The number of zones is still found on the CPU, so the suggestion is the same either way.
  The card merges many zones at a time, which finds more luck in shuffled maps: its
  suggestions were lower and varied more.

### Migration flows and indicators

Flows say how many people moved from one area to another. A pair of areas has two flows, one
each way, and need not be neighbours. A project can hold several sets, for example one for each
year:

```
zds project flows my.gpkg flows_2010.csv --name 2010
zds project indicators my.gpkg --flows 2010 --population POP2010 --output map.csv --each areas.csv
zds project indicators my.gpkg --flows 2010 --population POP2010 --run 1 --each zones.gpkg --flow-table flows.geojson --largest 100
```

- The file, CSV or Excel, is a list with a header and columns for origin, destination and movers, or a square
  table with origins as rows. Columns are found by their contents, or named with `--origin`,
  `--destination` and `--movers`. Codes must be the area ids, or those in a field given with
  `--codes`. A pair that is not in the file has no movers. `--sheet` names the sheet of a workbook.
- The command first shows what it read, in words such as "120 moved from A to B", so that a
  file the other way round is noticed (`--swap` turns it). Nothing is kept while codes are not
  on the map, pairs repeat or flows are below 0, until you say what to do with `--leave-out`,
  `--add-repeats` or `--zero-negatives`.
- `indicators` gives 23 for the whole map, among them migration intensity, effectiveness, net
  migration rate and distance moved, and 31 for each area, or for each zone with
  `--run` or `--study`. Moves between areas of the same zone are then moves inside it, and
  everyone still moved the distance between their own two areas. Population density is all
  people by the whole area, and the *mean* population density counts each area or zone the same. The short names are those of the
  IMAGE Studio. What the data cannot tell is left empty, never 0. The
  [methods](methods.md#migration-indicators-and-the-distance-model) and Appendix A of the manual have definitions and sources.
- `zds project model my.gpkg --flows 2010` fits how movement falls with distance: a doubly
  constrained spatial interaction model, which keeps the totals out of and into each area or zone.
  It gives the distance decay (beta), the fit, and with `--pairs` the movers that the model
  expects for every pair. Distance can count as a power or exponentially (`--decay`). The method is that
  of ASPIC by Prof John Stillwell. It takes up to 4,000 areas or zones. For the power decay, beta can be chosen in two ways: so that the
  mean distance moved is right, as in ASPIC, or with `--most-likely` so that the flows are most likely, which makes the mean
  *logarithm* of distance right. For UK districts in 2001 they are 1.508 and 1.623. For the exponential decay both are the same.
- `zds project scales my.gpkg --flows 2010 --from 10 --to 400 --step 10 --zonings 200 --model power` shows how the
  indicators and beta depend on the zones: it makes many random zonings for each number of zones and gives the spread of every
  indicator. `-o` saves the spread, and `--values` the value of every zoning. `--runs 1,2` compares the zonings of your own runs
  instead. `zds project scale-zoning` writes any one of the zonings. In the app this is "Effect of the zones" in the Migration tab.
- In the app, "Add migration flows…" loads a file with the same checks, and the Migration tab
  colours areas or zones by any indicator and draws the largest flows as arrows. Click an area
  or zone for its own flows and figures. Everything can be saved, arrows as lines too.
- Lite copies of a project keep the flows, but not the population fields.

## AI programs

Claude Code, Codex, LM Studio and other programs that speak the Model Context Protocol (MCP) can use
ZDS Studio: look at files, make projects, design zones, measure migration and export. They start the
app's own program, or `zds`, in the background:

```
claude mcp add zds -- "<path>/zds-studio.exe" mcp
codex mcp add zds -- "<path>/zds-studio.exe" mcp
```

LM Studio and others take `{"mcpServers": {"zds": {"command": "<path>/zds-studio.exe", "args": ["mcp"]}}}`
in their `mcp.json`. Projects go to `ZDS Studio` in your documents, or to `--folder`. An agent writes only
there, never replaces a file, and cannot download; only the assistant inside the app can. What it reads goes to the model
you use, so take a local one for confidential data.

## Project files

A project is a [GeoPackage](https://www.geopackage.org), which is a SQLite
database, so GIS programs can open it. `areas` holds the map and imported fields,
and every result of every run is a layer too: `zones_run_1` is the best of run 1,
`zones_run_1_rank_2` the next best, and so on, with the fields `area_id` and `zone_id`.
These layers are views and copy nothing. Results made by versions up to 0.6.1 get theirs at
the project's next run. Tables starting with `zds_` hold settings, contiguities and scores.

All zonings are in one table, `zds_zoning (run_id, rank, area, zone)`, where `area` is the
`fid` of `areas`. Zones are numbered from 1 within each result. `areas` has a spatial index,
which the result layers use as well.

- Original files are copied in and never changed. `zds project info` says if one
  has changed or moved since.
- Imported fields are never overwritten, so earlier results stay valid.
- **The project contains your source data.** Take care when sharing it if the data
  are confidential.

## Exports

A zoning can be saved as GeoPackage, shapefile, GeoParquet or CSV (without shapes), from
the results panel or with `zds project export`. There are two choices:

- **Areas**: `AreaID` and `ZoneID`, and none of your other fields.
- **Zones** (`--merged`): one shape for each zone, with the number of areas and totals of
  the fields used as goals. Take care with confidential data if some zones are small.

Merged zones keep the exact corners of the original map. Shapefiles cut field names to 10
characters. GeoParquet works for WGS 84 UTM zones and about 50 common coordinate systems,
most of them European; use another format for the rest. Exports never replace a project or
the files it was made from.

### Whole projects

"Export project…" and `zds project copy` save a project to pass on, in one of two forms, or
both at once:

- **Full**: everything, with the source data.
- **Lite**: the map, area codes, settings, migration flows and results, without any imported field,
  folder names or tables that other programs added. The app opens it like any project, and whoever has
  the original data can add it again.

A lite copy keeps the best zoning of each run and study. It can keep every zoning, but then the
source data may be worked out from the scores: in a test with 25 areas and 2,000 zonings, area
populations were recovered to within about 1% on average, knowing only their total
([Dinur and Nissim, 2003](https://doi.org/10.1145/773153.773173) describe the general problem). It can also hold totals of the goal fields for the zones of one
result. The program warns when a total is below 10, or another number you set, and when a zone
has only one area. The settings, with the names of fields, and the statistics of studies always
stay. These warnings do not replace the rules of your data provider.
