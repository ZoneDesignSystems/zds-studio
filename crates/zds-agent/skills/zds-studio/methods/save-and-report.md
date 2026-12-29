# Saving and reporting

**Files**, only if asked: export. `areas_with_zones` for a table to join, `merged_zones` for shapes with totals; csv, gpkg, shp or parquet. A whole project to share: *Export project…* in the app, full or lite, which leaves out the source data.

**For a paper**, describe_run gives nearly everything. Name all of these, in one short list:
- data: source, year, licence, size and number of areas
- goals with their fields and weights, and the number of zones and how it was chosen
- settings: fewest areas, compactness, neighbours, random starts, seed
- result: how well each goal was met, and how many starts agreed, exactly as `agreement` says
- program: ZDS Studio and its version, which is on the first page of the manual that *Help* opens. The same version, data, settings and seed give the same zones.

Limits to name: the design is the best found and not proven, and other zones could change results (`do-zones-matter`).
