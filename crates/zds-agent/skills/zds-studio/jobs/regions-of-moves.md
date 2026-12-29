# Regions that people rarely move out of

Like travel-to-work areas or housing markets, from moves of people between areas.

Always: `data`, `neighbours`, `moves-inside`, `zone-settings`, `number-of-zones`, `how-good`, `migration-indicators`
If needed: `several-goals` with `equal-totals` for regions of similar size; `distance-model`; `migration-scales`; `certain-borders`; `save-and-report`

## Ask
The number of regions, only if the person seems to have one in mind.

## Steps
1. The project needs moves. If it has none, get them; without moves this job is not possible.
2. No number given: find_number_of_zones shows a curve. The lowest point keeps the most moves beyond chance.
3. design_zones with keep_moves_inside, `field` the name of the moves.
4. Similar size wanted too: add equal_totals of the population. See `several-goals`, and usually try twice.
5. measure_migration with `run` shows what still moves between the regions.

## Judge and tell
- Tell both: the percent of moves that stay inside, and the percent that chance would keep. Only the difference is a merit of the borders.
- With two goals, tell what each cost the other.

## Avoid
- Calling moves of home commuting. Downloaded moves are changes of address, not journeys to work.
- Comparing the share inside between designs with different numbers of zones: fewer zones always keep more.
